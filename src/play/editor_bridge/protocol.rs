use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const EDITOR_BRIDGE_PROTOCOL_VERSION: &str = "1.0.0";

/// Incoming JSON-Lines request envelope from an external standalone editor (e.g. Heaven Composer).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EditorEnvelope {
    #[serde(default)]
    pub id: Option<u64>,
    #[serde(flatten)]
    pub request: EditorRequest,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum EditorRequest {
    Ping,
    GetState,
    GetApiSchema,
    LoadSong {
        song_id: String,
        #[serde(default)]
        difficulty: Option<String>,
        #[serde(default)]
        variation: Option<String>,
        #[serde(default)]
        paused: bool,
    },
    Seek {
        time_ms: f64,
    },
    SetPaused {
        paused: bool,
    },
    SetPlaybackRate {
        rate: f64,
    },
    SetBotplay {
        enabled: bool,
    },
    SetPractice {
        enabled: bool,
    },
    PatchNotes {
        #[serde(default)]
        player_notes: Option<Vec<EditorNotePatch>>,
        #[serde(default)]
        opponent_notes: Option<Vec<EditorNotePatch>>,
    },
    PatchEvents {
        events: Vec<EditorEventPatch>,
    },
    PatchStageProp {
        name: String,
        #[serde(default)]
        position: Option<[f32; 2]>,
        #[serde(default)]
        scale: Option<[f32; 2]>,
        #[serde(default)]
        visible: Option<bool>,
        #[serde(default)]
        opacity: Option<f32>,
        #[serde(default)]
        color: Option<String>,
        #[serde(default)]
        layer: Option<f32>,
    },
    PatchCharacterSlot {
        role: String,
        #[serde(default)]
        position: Option<[f32; 2]>,
        #[serde(default)]
        camera_offset: Option<[f32; 2]>,
        #[serde(default)]
        scale: Option<[f32; 2]>,
    },
    ReloadScript {
        id: String,
        source: String,
    },
    StartPlaytest {
        #[serde(default)]
        from_ms: f64,
        #[serde(default)]
        botplay: bool,
        #[serde(default)]
        practice: bool,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EditorNotePatch {
    pub time_ms: f64,
    pub lane: u8,
    #[serde(default)]
    pub sustain_length_ms: f64,
    #[serde(default)]
    pub kind: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EditorEventPatch {
    pub time_ms: f64,
    pub kind: String,
    #[serde(default)]
    pub value: Value,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EditorResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl EditorResponse {
    pub fn ok(id: Option<u64>, result: Value) -> Self {
        Self {
            id,
            ok: true,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: Option<u64>, error: impl Into<String>) -> Self {
        Self {
            id,
            ok: false,
            result: None,
            error: Some(error.into()),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EditorTelemetryEvent {
    pub event: String,
    pub data: Value,
}
