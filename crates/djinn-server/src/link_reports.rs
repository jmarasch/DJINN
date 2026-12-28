//! Listeners' reports on a linked server's songs go to the server that has
//! the music, so its admin can fix the song. On this side a report waits in
//! `link_reports_out` until the owner takes it (`send`, after each check-in
//! and at once when made); the owner keeps it in `link_reports`, shown in
//! Library Problems with the linked server's name. No names of people go.

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use djinn_store::{Link, REPORT_REASONS};
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiResult};
use crate::links::LinkAuth;
use crate::state::AppState;

/// Longest note taken from a linked server.
const MAX_NOTE: usize = 300;

pub fn router() -> Router<AppState> {
    Router::new().route("/links/report", post(take_report))
}

#[derive(Serialize, Deserialize)]
struct SentReport {
    /// The song's id on the server that has it.
    id: i64,
    reason: String,
    note: Option<String>,
}

/// A linked server's listener reported one of the songs shared with it.
async fn take_report(
    State(state): State<AppState>,
    LinkAuth(link): LinkAuth,
    Json(body): Json<SentReport>,
) -> ApiResult<StatusCode> {
    if link.status != "linked" {
        return Err(ApiError::conflict("not linked yet"));
    }
    if !REPORT_REASONS.contains(&body.reason.as_str()) {
        return Err(ApiError::bad_request("unknown reason"));
    }
    let folders = crate::link_catalog::shared_folders(&state, &link).await?;
    let shared = state
        .store
        .shared_song_path(
            &serde_json::to_string(&folders).map_err(anyhow::Error::from)?,
            body.id,
        )
        .await?
        .is_some();
    if !shared {
        return Err(ApiError::not_found());
    }
    let note: Option<String> = body
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(|n| {
            n.chars()
                .filter(|c| !c.is_control())
                .take(MAX_NOTE)
                .collect()
        });
    let name: String = link
        .name
        .chars()
        .filter(|c| !c.is_control())
        .take(60)
        .collect();
    if !state
        .store
        .save_link_report(
            body.id,
            &link.server_id,
            &name,
            &body.reason,
            note.as_deref(),
        )
        .await?
    {
        return Err(ApiError::not_found());
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Sends the reports waiting for this linked server. A refusal other than
/// the server being away drops the report, since it would never be taken.
pub(crate) async fn send(state: &AppState, link: &Link) {
    if link.status != "linked" {
        return;
    }
    let waiting = match state.store.link_reports_to_send(&link.server_id).await {
        Ok(w) => w,
        Err(e) => {
            tracing::warn!(error = %e, "couldn't read reports waiting for a linked server");
            return;
        }
    };
    for (track_id, their_id, user_id, reason, note) in waiting {
        let body = SentReport {
            id: their_id,
            reason,
            note,
        };
        match crate::links::signed_post(state, link, "/api/links/report", &body).await {
            Ok(_) => {}
            Err(e) if refused(&e) => {
                tracing::info!(error = %format!("{e:#}"), "a linked server didn't take a song report");
            }
            Err(_) => return,
        }
        if let Err(e) = state.store.link_report_sent(track_id, user_id).await {
            tracing::warn!(error = %e, "couldn't note a song report as sent");
        }
    }
}

/// The other server answered and said no (rather than not answering).
fn refused(e: &anyhow::Error) -> bool {
    e.downcast_ref::<reqwest::Error>()
        .and_then(reqwest::Error::status)
        .is_some_and(|s| {
            s.is_client_error()
                && s != reqwest::StatusCode::TOO_MANY_REQUESTS
                && s != reqwest::StatusCode::UNAUTHORIZED
        })
}

/// Sends a report just made on a linked song, if its server is linked.
pub(crate) fn send_soon(state: &AppState, track_id: i64) {
    let state = state.clone();
    tokio::spawn(async move {
        let Ok(Some(source)) = state.store.linked_source(track_id).await else {
            return;
        };
        if let Ok(Some(link)) = state.store.link_by_server(&source.server_id).await {
            send(&state, &link).await;
        }
    });
}
