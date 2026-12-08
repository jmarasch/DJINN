//! Visualizers for node screens: which styles are in the rotation, how they
//! take turns, and how each one looks. Set for the whole house here on Main
//! (Admin > Visualizers); a node can have its own instead (`nodes.visual`).
//! Nodes are sent what applies to them in each check-in and draw it
//! themselves.

use std::collections::BTreeMap;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::auth::AdminUser;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// Setting key: the house's visualizers, as JSON.
pub const VISUALS: &str = "visuals";

/// Every style a node can draw: shapes on any box, then the ones drawn on
/// the graphics chip.
pub const STYLES: &[&str] = &[
    "bars",
    "ring",
    "mirror",
    "wave",
    "spectrogram",
    "scope",
    "mountain",
    "vu",
    "circle",
    "particles",
    "terrain",
    "flyover",
    "warp",
    "tunnel",
    "plasma",
    "kaleidoscope",
    "nebula",
    "stars",
];

/// Whether a style is a MilkDrop preset: DJINN's own, `milk:<name>` (the
/// web app carries them), or one an admin added, `milk:added:<name>`
/// (`milkdrop.rs`). A screen that can't show it skips it.
pub fn is_milk(style: &str) -> bool {
    crate::milkdrop::is_added(style)
        || style.strip_prefix("milk:").is_some_and(|name| {
            (1..=40).contains(&name.len())
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        })
}

/// Seconds presets fade into each other until an admin says otherwise.
const DEFAULT_BLEND: f32 = 2.5;

fn default_blend() -> f32 {
    DEFAULT_BLEND
}

/// How the styles in the rotation take turns.
const CHANGES: &[&str] = &["song", "time", "never"];
const COLORS: &[&str] = &["default", "rainbow"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Visuals {
    /// The styles in the rotation, in order.
    pub styles: Vec<String>,
    /// "song" (the next one with each song), "time" (every `every_secs`) or
    /// "never" (only the first).
    pub change: String,
    pub every_secs: u32,
    /// Take turns in a random order instead of the list's.
    #[serde(default)]
    pub shuffle: bool,
    /// Seconds a MilkDrop preset fades into the next, 0 (a cut) to 10.
    #[serde(default = "default_blend")]
    pub blend_secs: f32,
    /// How each style looks, where it isn't the default.
    #[serde(default)]
    pub looks: BTreeMap<String, Look>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Look {
    /// How strongly it reacts, 0.25 to 3.
    pub intensity: f32,
    /// "default" or "rainbow" (colors turning slowly).
    pub colors: String,
}

impl Default for Visuals {
    fn default() -> Self {
        Visuals {
            styles: ["spectrogram", "bars", "wave", "ring", "plasma", "tunnel"]
                .map(str::to_owned)
                .to_vec(),
            change: "song".to_owned(),
            every_secs: 60,
            shuffle: false,
            blend_secs: DEFAULT_BLEND,
            looks: BTreeMap::new(),
        }
    }
}

impl Visuals {
    /// Refuses what a node couldn't draw.
    pub fn check(&self) -> ApiResult<()> {
        let known = |style: &String| STYLES.contains(&style.as_str()) || is_milk(style);
        if self.styles.is_empty() || !self.styles.iter().all(known) {
            return Err(ApiError::bad_request(
                "pick at least one visualizer DJINN knows",
            ));
        }
        if self
            .styles
            .iter()
            .enumerate()
            .any(|(i, style)| self.styles[..i].contains(style))
        {
            return Err(ApiError::bad_request("a visualizer is listed twice"));
        }
        if !CHANGES.contains(&self.change.as_str()) || !(5..=3600).contains(&self.every_secs) {
            return Err(ApiError::bad_request(
                "visualizers change with each song, every 5 seconds to an hour, or never",
            ));
        }
        if !(0.0..=10.0).contains(&self.blend_secs) {
            return Err(ApiError::bad_request("a fade lasts from 0 to 10 seconds"));
        }
        for (style, look) in &self.looks {
            if !known(style)
                || !(0.25..=3.0).contains(&look.intensity)
                || !COLORS.contains(&look.colors.as_str())
            {
                return Err(ApiError::bad_request("a visualizer's look is out of range"));
            }
        }
        Ok(())
    }
}

/// The house's visualizers (the default until an admin saves some).
pub async fn house(state: &AppState) -> ApiResult<Visuals> {
    Ok(state
        .store
        .get_setting(VISUALS)
        .await?
        .and_then(|json| serde_json::from_str::<Visuals>(&json).ok())
        .filter(|visuals| visuals.check().is_ok())
        .unwrap_or_default())
}

pub fn router() -> Router<AppState> {
    Router::new().route("/visuals", get(get_visuals).put(put_visuals))
}

async fn get_visuals(_: AdminUser, State(state): State<AppState>) -> ApiResult<Json<Visuals>> {
    Ok(Json(house(&state).await?))
}

async fn put_visuals(
    _: AdminUser,
    State(state): State<AppState>,
    Json(visuals): Json<Visuals>,
) -> ApiResult<Json<Visuals>> {
    visuals.check()?;
    // A rotation can only hold installed presets: ones it names are.
    crate::milkdrop::install_styles(&state, &visuals.styles).await?;
    state
        .store
        .set_setting(VISUALS, &serde_json::to_string(&visuals)?)
        .await?;
    Ok(Json(visuals))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{call, session};
    use axum::http::{Method, StatusCode};
    use djinn_store::Role;

    #[test]
    fn milkdrop_presets_are_styles_with_plain_names() {
        assert!(is_milk("milk:warp"));
        assert!(is_milk("milk:added:Neon Rain 2.0"));
        assert!(!is_milk("milk:Neon Rain"));
        assert!(!is_milk("milk:"));
        assert!(!is_milk("milk:added:"));
        assert!(!is_milk("milk:../secret"));
        assert!(!is_milk("milk:a/b"));
        assert!(!is_milk("pulse"));
    }

    #[test]
    fn only_drawable_visuals_pass() {
        assert!(Visuals::default().check().is_ok());
        let with = |change: fn(&mut Visuals)| {
            let mut visuals = Visuals::default();
            change(&mut visuals);
            visuals.check().is_ok()
        };
        assert!(!with(|v| v.styles.clear()));
        assert!(!with(|v| v.styles.push("lasers".into())));
        assert!(!with(|v| v.styles.push("bars".into())));
        assert!(!with(|v| v.change = "sometimes".into()));
        assert!(!with(|v| v.every_secs = 1));
        assert!(!with(|v| v.blend_secs = 11.0));
        assert!(!with(|v| v.blend_secs = -1.0));
        assert!(with(|v| v.blend_secs = 0.0));
        // Saved before the fade could be set: the old length.
        let old: Visuals =
            serde_json::from_str(r#"{"styles":["bars"],"change":"song","every_secs":60}"#).unwrap();
        assert_eq!(old.blend_secs, DEFAULT_BLEND);
        assert!(!with(|v| {
            v.looks.insert(
                "bars".into(),
                Look {
                    intensity: 9.0,
                    colors: "default".into(),
                },
            );
        }));
        assert!(with(|v| {
            v.looks.insert(
                "plasma".into(),
                Look {
                    intensity: 1.5,
                    colors: "rainbow".into(),
                },
            );
        }));
    }

    #[tokio::test]
    async fn admins_set_the_house_visuals() {
        let state = AppState::for_tests().await;
        let admin = session(&state, "ana", Role::Admin).await;
        let user = session(&state, "bo", Role::User).await;
        let (status, _) = call(&state, Method::GET, "/api/visuals", None, Some(&user)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let visuals = Visuals {
            styles: vec!["vu".into(), "stars".into()],
            change: "time".into(),
            ..Visuals::default()
        };
        let body = serde_json::to_string(&visuals).unwrap();
        let (status, _) = call(
            &state,
            Method::PUT,
            "/api/visuals",
            Some(&body),
            Some(&admin),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(house(&state).await.unwrap(), visuals);
    }
}
