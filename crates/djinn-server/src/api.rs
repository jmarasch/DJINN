//! REST API mounted under `/api`.

use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use qrcode::render::svg;
use qrcode::QrCode;
use serde::Serialize;

use crate::error::ApiResult;

use crate::state::AppState;
use crate::{
    accounts, ai, ai_listener, ai_work, audio_api, auth, backup, cast_api, compare, convert,
    duplicates, editable, editor_api, editor_files, editor_import, editor_lookup, editor_lyrics,
    folders, go, go_library, identify_api, library_api, likes_api, link_catalog, link_copies,
    link_files, link_reports, links, lyrics, lyrics_import, lyrics_verify, mood_api, nodes,
    party_api, party_modes, player_api, playlist_api, playlist_import, problem_look, problems_api,
    protected, quarantine, rooms_api, scheduled_check, smart, sse, stats_api, submissions,
    system_api, tv_api, two_step, update, wishes_api,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/events", get(sse::events))
        .route("/join", get(join))
        .route("/join/qr.svg", get(join_qr))
        .merge(auth::router())
        .merge(accounts::router())
        .merge(two_step::router())
        .merge(go::api_router())
        .merge(go_library::router())
        .merge(submissions::router())
        .merge(convert::router())
        .merge(library_api::router())
        .merge(likes_api::router())
        .merge(ai_listener::router())
        .merge(ai_work::router())
        .merge(compare::router())
        .merge(editable::router())
        .merge(editor_api::router())
        .merge(editor_files::router())
        .merge(quarantine::router())
        .merge(editor_import::router())
        .merge(editor_lyrics::router())
        .merge(editor_lookup::router())
        .merge(lyrics::router())
        .merge(lyrics_import::router())
        .merge(nodes::router())
        .merge(links::router())
        .merge(link_catalog::router())
        .merge(link_files::router())
        .merge(link_copies::router())
        .merge(link_reports::router())
        .merge(crate::visuals::router())
        .merge(crate::milkdrop::router())
        .merge(crate::milkdrop::go_router())
        .merge(crate::language::router())
        .merge(crate::content::router())
        .merge(crate::appearance::router())
        .merge(crate::discover::router())
        .merge(rooms_api::router())
        .merge(problems_api::router())
        .merge(problem_look::router())
        .merge(lyrics_verify::router())
        .merge(crate::lyrics_files::router())
        .merge(crate::mp3_check::router())
        .merge(crate::genre_groups::router())
        .merge(crate::genre_sources::router())
        .merge(protected::router())
        .merge(duplicates::router())
        .merge(scheduled_check::router())
        .merge(stats_api::router())
        .merge(wishes_api::router())
        .merge(player_api::router())
        .merge(playlist_api::router())
        .merge(playlist_import::router())
        .merge(party_api::router())
        .merge(party_modes::router())
        .merge(mood_api::router())
        .merge(crate::schedule::router())
        .merge(audio_api::router())
        .merge(tv_api::router())
        .merge(cast_api::router())
        .merge(smart::router())
        .merge(ai::router())
        .merge(identify_api::router())
        .merge(update::router())
        .merge(folders::router())
        .merge(backup::router())
        .merge(system_api::router())
        // Without this, unknown API paths would fall through to the SPA.
        .fallback(not_found)
}

#[derive(Serialize)]
struct Health {
    status: &'static str,
    version: &'static str,
}

async fn health() -> Json<Health> {
    Json(Health {
        status: "ok",
        version: env!("DJINN_RELEASE_VERSION"),
    })
}

#[derive(Serialize)]
struct Join {
    url: String,
    /// Windows has this network set to Public, so phones can't get in.
    public_network: bool,
}

/// The address guests open. Public: the join page is shown on a screen
/// for people who aren't signed in yet.
/// A join link can name the room the guest walks into.
#[derive(serde::Deserialize)]
struct JoinQuery {
    room: Option<i64>,
}

/// The address guests open, walking them into `room` (Main's needs none).
pub(crate) fn join_url_for(state: &AppState, room: Option<i64>) -> String {
    match room.filter(|r| *r != djinn_store::MAIN_ROOM) {
        Some(room) => format!("{}/?room={room}", state.join_url.base()),
        None => state.join_url.get(),
    }
}

async fn join(State(state): State<AppState>, Query(query): Query<JoinQuery>) -> Json<Join> {
    // Answers with the last check; a reload shows a newer one.
    crate::network::refresh(&state);
    Json(Join {
        url: join_url_for(&state, query.room),
        public_network: state.network.public(),
    })
}

async fn join_qr(
    State(state): State<AppState>,
    Query(query): Query<JoinQuery>,
) -> ApiResult<impl IntoResponse> {
    let url = join_url_for(&state, query.room);
    Ok(([(header::CONTENT_TYPE, "image/svg+xml")], qr_svg(&url)?))
}

/// A QR code for `url`, as an SVG image.
pub fn qr_svg(url: &str) -> anyhow::Result<String> {
    Ok(QrCode::new(url.as_bytes())?
        .render::<svg::Color>()
        .min_dimensions(320, 320)
        .dark_color(svg::Color("#14111f"))
        .light_color(svg::Color("#ffffff"))
        .build())
}

async fn not_found() -> StatusCode {
    StatusCode::NOT_FOUND
}
