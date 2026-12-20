use serde::Serialize;

#[derive(Debug, Default, Serialize)]
pub struct SyncDiagnostics {
    pub audio_probe: Option<AudioProbeTrace>,
    pub global_candidates: Vec<GlobalCandidateTrace>,
    pub split_segments: Vec<SplitSegmentTrace>,
    pub cue_decisions: Vec<CueDecisionTrace>,
}

#[derive(Debug, Serialize)]
pub struct AudioProbeTrace {
    pub has_center: bool,
    pub mode: AudioMix,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioMix {
    Center,
    Downmix,
}

#[derive(Debug, Serialize)]
pub struct GlobalCandidateTrace {
    pub fps_ratio: f64,
    pub offset_ms: i64,
    pub score: f64,
}

pub type SplitSegmentTrace = crate::SplitSegment;

#[derive(Debug, Serialize)]
pub struct CueDecisionTrace {
    pub cue_index: usize,
    pub start_before_ms: u64,
    pub end_before_ms: u64,
    pub start_after_ms: u64,
    pub end_after_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waveform: Option<WaveformTrace>,
}

#[derive(Debug, Serialize)]
pub struct WaveformTrace {
    pub bars: String,
    pub advanced_ms: u64,
    pub extended_ms: u64,
}
