//! `hoplet login` and `hoplet logout [--revoke]`.

use std::io::{IsTerminal, Write};

use clap::Args;
use hoplet_api::{DeviceLoginRequest, ExchangePairingRequest};
use hoplet_client::{Client as RawClient, ClientError, ClientOptions};
use serde_json::json;

use crate::api::Client;
use crate::config::{Config, Context, normalize_url};
use crate::error::{CliError, CliResult};
use crate::output::{OutputOpts, label, print_structured};

#[derive(Args)]
pub struct LoginArgs {
    /// Server address, e.g. https://hoplet.example.com
    #[arg(value_name = "URL", required_unless_present = "url_flag")]
    pub url: Option<String>,
    /// Server address (alias for positional <URL>).
    #[arg(long = "url", value_name = "URL", conflicts_with = "url", hide = true)]
    pub url_flag: Option<String>,
    /// Name for this context. Defaults to the server's host name.
    #[arg(long)]
    pub name: Option<String>,
    /// Sign in with email and password (mints a revocable device token; prompts for password/2FA).
    #[arg(long, conflicts_with_all = ["token", "pair"])]
    pub email: Option<String>,
    /// Exchange a one-time pairing code (from `hoplet devices pair` or `hoplet-server devices pair`).
    #[arg(long, value_name = "CODE", conflicts_with_all = ["token", "email"])]
    pub pair: Option<String>,
    /// Label for this CLI device when signing in with email/password or `--pair`.
    #[arg(long)]
    pub device_name: Option<String>,
    /// API token. Prefer HOPLET_TOKEN or interactive sign-in, which keep secrets out of shell history.
    #[arg(long, env = "HOPLET_TOKEN", hide_env_values = true)]
    pub token: Option<String>,
    /// Pin a self-signed / Private CA TLS certificate SHA-256 fingerprint (for `--tls internal` servers).
    #[arg(long)]
    pub tls_pin: Option<String>,
}

#[derive(Args)]
pub struct LogoutArgs {
    /// Context name to remove. Defaults to the current context.
    pub name: Option<String>,
    /// Also revoke this credential on the server before removing the local context.
    #[arg(long)]
    pub revoke: bool,
}

fn default_cli_device_name(explicit: Option<&str>) -> String {
    if let Some(name) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return name.to_string();
    }
    let host = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "cli".into());
    format!("{host} · hoplet CLI")
}

fn prompt_line(prompt: &str) -> CliResult<String> {
    eprint!("{prompt}: ");
    std::io::stderr().flush().ok();
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .map_err(|e| CliError::message(format!("could not read input: {e}")))?;
    Ok(line.trim().to_string())
}

fn prompt_secret(prompt: &str) -> CliResult<String> {
    eprint!("{prompt}: ");
    std::io::stderr().flush().ok();
    console::Term::stderr()
        .read_secure_line()
        .map_err(|e| CliError::message(format!("could not read secret: {e}")))
}

fn build_unauthed_client(
    url: &str,
    pinned_tls: Option<String>,
    verbose: bool,
    warn_skew: bool,
) -> CliResult<RawClient> {
    Ok(RawClient::build(ClientOptions {
        base_url: url.to_string(),
        token: None,
        pinned_tls_sha256: pinned_tls,
        user_agent: concat!("hoplet-cli/", env!("CARGO_PKG_VERSION")).into(),
        verbose,
        warn_skew,
        extra_headers: Vec::new(),
    })?)
}

async fn login_with_password(
    client: &RawClient,
    initial_email: Option<String>,
    device_name: String,
) -> CliResult<hoplet_api::PairedDevice> {
    if !std::io::stdin().is_terminal() {
        return Err(CliError::auth(
            "password sign-in requires an interactive terminal. For CI, set HOPLET_TOKEN or pass --pair <code>",
        ));
    }
    let email = match initial_email {
        Some(e) => e.trim().to_string(),
        None => prompt_line("Email")?,
    };
    if email.is_empty() {
        return Err(CliError::auth("email is required"));
    }
    let password = prompt_secret("Password")?;
    if password.is_empty() {
        return Err(CliError::auth("password is required"));
    }

    let mut new_password: Option<String> = None;
    let mut challenge_token: Option<String> = None;
    let mut totp_code: Option<String> = None;

    loop {
        let req = DeviceLoginRequest {
            email: if challenge_token.is_some() {
                String::new()
            } else {
                email.clone()
            },
            password: if challenge_token.is_some() {
                String::new()
            } else {
                password.clone()
            },
            code: totp_code.clone(),
            challenge_token: challenge_token.clone(),
            new_password: new_password.clone(),
            device_name: device_name.clone(),
        };
        match client.device_login(&req).await {
            Ok(paired) => return Ok(paired),
            Err(ClientError::SecondFactorRequired {
                challenge_token: tok,
                ..
            }) => {
                challenge_token = tok;
                let code = prompt_line("Authenticator or recovery code")?;
                if code.is_empty() {
                    return Err(CliError::auth("authenticator code is required"));
                }
                totp_code = Some(code);
            }
            Err(ClientError::ChallengeExpired(_)) => {
                eprintln!("Sign-in challenge expired; retrying with your password.");
                challenge_token = None;
                totp_code = None;
            }
            Err(ClientError::PasswordChangeRequired(_)) => {
                eprintln!(
                    "Your account has a temporary password. Choose a permanent password (min 10 characters)."
                );
                let next_pw = prompt_secret("New password")?;
                if next_pw.chars().count() < 10 {
                    return Err(CliError::message("password must be at least 10 characters"));
                }
                let confirm = prompt_secret("Confirm new password")?;
                if next_pw != confirm {
                    return Err(CliError::message("passwords do not match"));
                }
                new_password = Some(next_pw);
                challenge_token = None;
                totp_code = None;
            }
            Err(e) => return Err(CliError::from(e)),
        }
    }
}

pub async fn run_login(
    config: &mut Config,
    args: LoginArgs,
    insecure: bool,
    verbose: bool,
    out: OutputOpts,
) -> CliResult<()> {
    let raw_url = args
        .url
        .or(args.url_flag)
        .ok_or_else(|| CliError::message("server URL is required"))?;
    let url = normalize_url(&raw_url, insecure)?;
    let pinned_tls =
        crate::commands::setup::resolve_tls_pin(url.as_str(), args.tls_pin.as_deref(), out.yes)
            .await?;
    let device_name = default_cli_device_name(args.device_name.as_deref());

    let (token, user, org, role) = if let Some(pair_code) = args.pair {
        let client = build_unauthed_client(
            url.as_str(),
            pinned_tls.clone(),
            verbose,
            !out.is_structured(),
        )?;
        let paired = client
            .exchange_pairing(&ExchangePairingRequest {
                code: pair_code.trim().to_string(),
                device_name,
            })
            .await?;
        (paired.secret, paired.user, paired.org, paired.role)
    } else if let Some(email) = args.email {
        let client = build_unauthed_client(
            url.as_str(),
            pinned_tls.clone(),
            verbose,
            !out.is_structured(),
        )?;
        let paired = login_with_password(&client, Some(email), device_name).await?;
        (paired.secret, paired.user, paired.org, paired.role)
    } else if let Some(token) = args.token {
        let token = token.trim().to_string();
        if token.is_empty() {
            return Err(CliError::auth("the token is empty"));
        }
        let mut probe_ctx = Context::basic(url.to_string(), token.clone());
        probe_ctx.pinned_tls_sha256 = pinned_tls.clone();
        let me = Client::with_options(probe_ctx, verbose, !out.is_structured())?
            .me()
            .await
            .map_err(|e| match e {
                CliError::Auth(m) => {
                    CliError::auth(format!("could not sign in with that token: {m}"))
                }
                CliError::Network(m) => {
                    CliError::network(format!("could not sign in with that token: {m}"))
                }
                other => CliError::message(format!("could not sign in with that token: {other}")),
            })?;
        (token, me.user, me.org, me.role)
    } else {
        if !std::io::stdin().is_terminal() {
            return Err(CliError::auth(
                "no credentials given. Set HOPLET_TOKEN, pass --pair <code>, or run in a terminal to sign in interactively",
            ));
        }
        eprintln!("Sign in to {}:", url.as_str().trim_end_matches('/'));
        eprintln!("  [1] Email & password (default)");
        eprintln!("  [2] One-time pairing code");
        eprintln!("  [3] API token");
        let choice = prompt_line("Method [1]")?;
        match choice.as_str() {
            "" | "1" | "password" | "email" => {
                let client = build_unauthed_client(
                    url.as_str(),
                    pinned_tls.clone(),
                    verbose,
                    !out.is_structured(),
                )?;
                let paired = login_with_password(&client, None, device_name).await?;
                (paired.secret, paired.user, paired.org, paired.role)
            }
            "2" | "pair" => {
                let code = prompt_line("Pairing code (e.g. ABCD-EFGH)")?;
                if code.is_empty() {
                    return Err(CliError::auth("pairing code is empty"));
                }
                let client = build_unauthed_client(
                    url.as_str(),
                    pinned_tls.clone(),
                    verbose,
                    !out.is_structured(),
                )?;
                let paired = client
                    .exchange_pairing(&ExchangePairingRequest { code, device_name })
                    .await?;
                (paired.secret, paired.user, paired.org, paired.role)
            }
            "3" | "token" => {
                let token = prompt_secret("API token")?;
                let token = token.trim().to_string();
                if token.is_empty() {
                    return Err(CliError::auth("the token is empty"));
                }
                let mut probe_ctx = Context::basic(url.to_string(), token.clone());
                probe_ctx.pinned_tls_sha256 = pinned_tls.clone();
                let me = Client::with_options(probe_ctx, verbose, !out.is_structured())?
                    .me()
                    .await
                    .map_err(|e| match e {
                        CliError::Auth(m) => {
                            CliError::auth(format!("could not sign in with that token: {m}"))
                        }
                        CliError::Network(m) => {
                            CliError::network(format!("could not sign in with that token: {m}"))
                        }
                        other => {
                            CliError::message(format!("could not sign in with that token: {other}"))
                        }
                    })?;
                (token, me.user, me.org, me.role)
            }
            other => {
                return Err(CliError::message(format!(
                    "unknown sign-in method `{other}` (choose 1, 2, or 3)"
                )));
            }
        }
    };

    let mut ctx = Context::basic(url.to_string(), token);
    ctx.pinned_tls_sha256 = pinned_tls;
    ctx.user = Some(user.email.clone());
    ctx.org = Some(org.name.clone());
    ctx.role = Some(label(&role));

    let name = match args.name {
        Some(n) => n,
        None => url.host_str().unwrap_or("default").to_string(),
    };
    config.contexts.insert(name.clone(), ctx);
    config.current = Some(name.clone());
    config.save()?;
    if out.is_structured() {
        return print_structured(
            &json!({
                "context": name,
                "server": url.as_str().trim_end_matches('/'),
                "user": user,
                "organization": org,
                "role": role,
            }),
            out.format,
        );
    }
    if out.is_name() {
        println!("{name}");
        return Ok(());
    }
    println!(
        "Signed in to {} as {} ({}). Context: {name}",
        org.name,
        user.email,
        label(&role)
    );
    Ok(())
}

pub async fn run_logout(
    config: &mut Config,
    args: LogoutArgs,
    context_flag: Option<&str>,
    verbose: bool,
    out: OutputOpts,
) -> CliResult<()> {
    let name = args
        .name
        .or_else(|| context_flag.map(str::to_owned))
        .or_else(|| config.current.clone());
    let Some(name) = name else {
        return Err(CliError::not_found("there is no context to remove"));
    };
    let mut revoked_id: Option<String> = None;
    if args.revoke {
        let ctx = config.resolve(Some(&name))?;
        let api = Client::with_options(ctx.clone(), verbose, !out.is_structured())?;
        match api.revoke_current_token().await {
            Ok(tok) => {
                revoked_id = Some(tok.id);
            }
            Err(CliError::NotFound(_) | CliError::Auth(_)) => {
                // Backward-compatible fallback for older servers without DELETE /api/v1/tokens/current
                // (where `/tokens/{id}` answers 404 for device tokens or 403 for API tokens).
                let tokens = api.list_tokens().await?;
                let mut candidates: Vec<(bool, hoplet_api::ApiToken)> = tokens
                    .into_iter()
                    .filter(|t| ctx.token.starts_with(&t.prefix))
                    .map(|t| (false, t))
                    .collect();
                if let Ok(devices) = api.list_devices().await {
                    candidates.extend(
                        devices
                            .into_iter()
                            .filter(|t| ctx.token.starts_with(&t.prefix))
                            .map(|t| (true, t)),
                    );
                }
                match candidates.as_slice() {
                    [(is_device, tok)] => {
                        if *is_device {
                            api.revoke_device(&tok.id).await?;
                        } else {
                            api.delete_token(&tok.id).await?;
                        }
                        revoked_id = Some(tok.id.clone());
                    }
                    [] => {
                        return Err(CliError::not_found(
                            "could not match this credential on the server to revoke it; inspect with: hoplet tokens ls / hoplet devices ls",
                        ));
                    }
                    _ => {
                        return Err(CliError::message(
                            "multiple server credentials share this prefix; revoke manually with: hoplet tokens revoke <id> or hoplet devices revoke <id>",
                        ));
                    }
                }
            }
            Err(e) => return Err(e),
        }
    }
    config.remove(&name)?;
    config.save()?;
    if out.is_structured() {
        return print_structured(
            &json!({
                "removed": name,
                "revoked": revoked_id.is_some(),
                "revoked_token_id": revoked_id,
            }),
            out.format,
        );
    }
    if out.is_name() {
        println!("{name}");
        return Ok(());
    }
    if let Some(id) = revoked_id {
        println!("Revoked token {id} and removed context {name}");
    } else {
        println!("Removed {name}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct TestCli {
        #[command(flatten)]
        login: LoginArgs,
    }

    #[test]
    fn login_accepts_positional_url_and_url_flag() {
        let pos = TestCli::try_parse_from([
            "login",
            "https://hoplet.example.com",
            "--token",
            "hoplet_abc",
        ])
        .unwrap();
        assert_eq!(pos.login.url.as_deref(), Some("https://hoplet.example.com"));
        assert_eq!(pos.login.url_flag, None);
        assert_eq!(pos.login.token.as_deref(), Some("hoplet_abc"));

        let flag = TestCli::try_parse_from([
            "login",
            "--url",
            "https://hoplet.example.com",
            "--token",
            "hoplet_abc",
        ])
        .unwrap();
        assert_eq!(flag.login.url, None);
        assert_eq!(
            flag.login.url_flag.as_deref(),
            Some("https://hoplet.example.com")
        );
        assert_eq!(flag.login.token.as_deref(), Some("hoplet_abc"));
    }

    #[test]
    fn login_accepts_email_and_pair_modes() {
        let email = TestCli::try_parse_from([
            "login",
            "https://hoplet.example.com",
            "--email",
            "dev@example.com",
        ])
        .unwrap();
        assert_eq!(email.login.email.as_deref(), Some("dev@example.com"));

        let pair =
            TestCli::try_parse_from(["login", "https://hoplet.example.com", "--pair", "ABCD-EFGH"])
                .unwrap();
        assert_eq!(pair.login.pair.as_deref(), Some("ABCD-EFGH"));

        assert!(
            TestCli::try_parse_from([
                "login",
                "https://hoplet.example.com",
                "--pair",
                "ABCD-EFGH",
                "--token",
                "hoplet_abc",
            ])
            .is_err()
        );
    }
}
