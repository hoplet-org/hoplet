//! `hoplet approvals <show|approve|reject> <plan-id>`: decide a pending plan from the
//! terminal, with an optional reason that is returned to the waiting agent.
//!
//! Wire types: `hoplet_api::{ApprovalRequest, DecideApprovalRequest, ApprovalDecisionKind}`.
//! Decisions go to `POST /api/v1/approvals/{plan_id}/decide`, which only accepts a
//! signed-in person. An agent's own token is refused by the server.

use clap::{Args, Subcommand};
use hoplet_api::{ApprovalDecisionKind, ApprovalRequest, DecideApprovalRequest};

use crate::api::{Client, segment};
use crate::error::{CliError, CliResult};
use crate::output::{OutputOpts, label, print_names, print_structured, relative_time, table};

const MAX_REASON_CHARS: usize = 500;

#[derive(Args)]
pub struct ApprovalsArgs {
    #[command(subcommand)]
    pub action: ApprovalsCommand,
}

#[derive(Subcommand)]
pub enum ApprovalsCommand {
    /// List plans waiting for a decision.
    Ls,
    /// Show what a pending plan would do, its requester, and its decision if any.
    Show {
        /// Plan id (e.g. `pln_...`).
        plan_id: String,
    },
    /// Approve a pending plan.
    Approve {
        /// Plan id (e.g. `pln_...`).
        plan_id: String,
        /// Optional note for the waiting agent (at most 500 characters).
        #[arg(long, value_name = "TEXT")]
        reason: Option<String>,
    },
    /// Reject a pending plan. The reason is returned to the waiting agent; pass one.
    Reject {
        /// Plan id (e.g. `pln_...`).
        plan_id: String,
        /// Why it was rejected, so the agent can adjust (at most 500 characters).
        #[arg(long, value_name = "TEXT")]
        reason: Option<String>,
    },
}

pub async fn run(api: &Client, args: ApprovalsArgs, out: OutputOpts) -> CliResult<()> {
    match args.action {
        ApprovalsCommand::Ls => {
            let pending: Vec<ApprovalRequest> = api.get("/api/v1/approvals").await?;
            if out.is_structured() {
                return print_structured(&pending, out.format);
            }
            if out.is_name() {
                let ids: Vec<String> = pending.iter().map(|c| c.plan_id.clone()).collect();
                print_names(&ids);
                return Ok(());
            }
            let rows = pending
                .iter()
                .map(|c| {
                    vec![
                        c.plan_id.clone(),
                        c.project_name.clone(),
                        format!("{} ({})", c.requester.name, c.requester.origin),
                        label(&c.status),
                        c.destructive_ops.len().to_string(),
                        relative_time(&c.expires_at),
                    ]
                })
                .collect();
            table(
                &[
                    "PLAN",
                    "PROJECT",
                    "REQUESTER",
                    "STATUS",
                    "DESTRUCTIVE",
                    "EXPIRES",
                ],
                rows,
                Some("Nothing is waiting for approval."),
                out.wide,
            );
        }
        ApprovalsCommand::Show { plan_id } => {
            let card: ApprovalRequest = api
                .get(&format!("/api/v1/approvals/{}", segment(plan_id.trim())))
                .await?;
            if out.is_structured() {
                return print_structured(&card, out.format);
            }
            print_card(&card);
        }
        ApprovalsCommand::Approve { plan_id, reason } => {
            let reason = clean_reason(reason)?;
            let card = decide(api, &plan_id, ApprovalDecisionKind::Approve, reason).await?;
            if out.is_structured() {
                return print_structured(&card, out.format);
            }
            println!("✔ Approved {} on {}", card.plan_id, card.project_name);
        }
        ApprovalsCommand::Reject { plan_id, reason } => {
            let reason = clean_reason(reason)?;
            let card = decide(api, &plan_id, ApprovalDecisionKind::Reject, reason).await?;
            if out.is_structured() {
                return print_structured(&card, out.format);
            }
            println!("✔ Rejected {} on {}", card.plan_id, card.project_name);
            if let Some(reason) = card.decision.as_ref().and_then(|d| d.reason.as_deref()) {
                println!("  Reason sent to the agent: {reason}");
            }
        }
    }
    Ok(())
}

async fn decide(
    api: &Client,
    plan_id: &str,
    decision: ApprovalDecisionKind,
    reason: Option<String>,
) -> CliResult<ApprovalRequest> {
    let body = DecideApprovalRequest { decision, reason };
    let path = format!("/api/v1/approvals/{}/decide", segment(plan_id.trim()));
    api.post(&path, Some(&body)).await
}

/// Trim the reason, drop it when blank, and enforce the server's length limit locally.
fn clean_reason(raw: Option<String>) -> CliResult<Option<String>> {
    let Some(raw) = raw else { return Ok(None) };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > MAX_REASON_CHARS {
        return Err(CliError::message(format!(
            "reason is {} characters; the limit is {MAX_REASON_CHARS}",
            trimmed.chars().count()
        )));
    }
    Ok(Some(trimmed.to_string()))
}

fn print_card(card: &ApprovalRequest) {
    println!("{}", card.summary);
    println!("Plan        {}", card.plan_id);
    println!("Project     {}", card.project_name);
    println!("Status      {}", label(&card.status));
    println!(
        "Requester   {} ({})",
        card.requester.name, card.requester.origin
    );
    println!("Created     {}", relative_time(&card.created_at));
    println!("Expires     {}", card.expires_at);
    if !card.destructive_ops.is_empty() {
        println!("Destructive {}", card.destructive_ops.join(", "));
    }
    for warning in &card.warnings {
        println!("Warning     {warning}");
    }
    println!(
        "Last backup {}",
        card.last_backup_at
            .as_deref()
            .map(relative_time)
            .unwrap_or_else(|| "none".into())
    );
    if let Some(url) = &card.approval_url {
        println!("Review      {url}");
    }
    if let Some(decision) = &card.decision {
        println!(
            "Decision    {} by {} via {} at {}",
            label(&decision.decision),
            decision.actor,
            label(&decision.source),
            decision.decided_at
        );
        if let Some(reason) = &decision.reason {
            println!("Reason      {reason}");
        }
    }
    println!();
    println!("{}", card.rendered_diff.trim_end());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_are_trimmed_optional_and_bounded() {
        assert_eq!(clean_reason(None).unwrap(), None);
        assert_eq!(clean_reason(Some("   ".into())).unwrap(), None);
        assert_eq!(
            clean_reason(Some("  too big: cut RAM first ".into())).unwrap(),
            Some("too big: cut RAM first".into())
        );
        let long = "x".repeat(MAX_REASON_CHARS + 1);
        assert!(clean_reason(Some(long)).is_err());
        let exact = "x".repeat(MAX_REASON_CHARS);
        assert!(clean_reason(Some(exact)).is_ok());
    }

    #[test]
    fn decision_body_uses_wire_names() {
        let body = DecideApprovalRequest {
            decision: ApprovalDecisionKind::Reject,
            reason: Some("wait for backup".into()),
        };
        let json = serde_json::to_value(&body).unwrap();
        assert_eq!(json["decision"], "reject");
        assert_eq!(json["reason"], "wait for backup");
        let no_reason = serde_json::to_value(DecideApprovalRequest {
            decision: ApprovalDecisionKind::Approve,
            reason: None,
        })
        .unwrap();
        assert!(no_reason.get("reason").is_none());
    }
}
