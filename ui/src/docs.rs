//! UI-side documents of the artifact that the backend never reads:
//! `journey`, `kana`, `mined`. Unknown fields are preserved.

use michi_core::de;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PointState {
    /// When it was marked as studied (ms), 0 = not studied.
    #[serde(deserialize_with = "de::f64_any", skip_serializing_if = "is_zero")]
    pub studied: f64,
    /// Practice attempts / correct ones (Frases).
    #[serde(deserialize_with = "de::f64_any", skip_serializing_if = "is_zero")]
    pub tries: f64,
    #[serde(deserialize_with = "de::f64_any", skip_serializing_if = "is_zero")]
    pub ok: f64,
    /// When a graded reading was completed.
    #[serde(deserialize_with = "de::f64_any", skip_serializing_if = "is_zero")]
    pub read: f64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Journey {
    /// station → 1 (passed when positioning) or the time it was cleared.
    #[serde(deserialize_with = "de::f64_map")]
    pub done: BTreeMap<String, f64>,
    /// station → best boss score (%).
    #[serde(deserialize_with = "de::f64_map")]
    pub best: BTreeMap<String, f64>,
    pub points: BTreeMap<String, PointState>,
    /// station → when the stamp was earned.
    #[serde(deserialize_with = "de::f64_map")]
    pub stamps: BTreeMap<String, f64>,
    /// sentence id → spoken with 🎤 (count or time).
    #[serde(deserialize_with = "de::f64_map", skip_serializing_if = "BTreeMap::is_empty")]
    pub spoke: BTreeMap<String, f64>,
    /// sign word → times read correctly.
    #[serde(deserialize_with = "de::f64_map", skip_serializing_if = "BTreeMap::is_empty")]
    pub signs: BTreeMap<String, f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub u: Option<f64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Journey {
    pub fn studied(&self, pid: &str) -> bool {
        self.points.get(pid).map(|x| x.studied > 0.0).unwrap_or(false)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KanaDoc {
    /// kana → [attempts, correct, average ms]
    pub s: BTreeMap<String, Vec<f64>>,
    /// game → best score
    #[serde(deserialize_with = "de::f64_map", skip_serializing_if = "BTreeMap::is_empty")]
    pub best: BTreeMap<String, f64>,
    /// Same numbers as `s`, per game (`type`, `flash`, `rain`, `listen`,
    /// `write`): game → kana → [attempts, correct, average ms].
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub m: BTreeMap<String, BTreeMap<String, Vec<f64>>>,
    /// 打 Kana digitado: chosen kana, options and past sessions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub typing: Option<TypingDoc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub u: Option<f64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Options of 打 Kana digitado.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct TypingOpts {
    /// When an answer is sent: `never` (Enter or space), `correct` (as soon
    /// as it is right) or `always` (also as soon as it can no longer be right).
    pub submit: String,
    /// Pause after a mistake in `always` mode (ms).
    pub mistake_ms: f64,
    /// A missed kana goes back into the queue.
    pub requeue: bool,
    /// Show ✗ while the typed letters cannot lead to the answer.
    pub mark: bool,
    pub progress: bool,
    /// A little burst on each right answer.
    pub party: bool,
    /// Kana font: `hand` (Klee One), `gothic` (BIZ UDPGothic) or `random`.
    pub font: String,
    /// Read the kana aloud after each answer.
    pub voice: bool,
    /// 0–100
    pub voice_vol: f64,
    /// Right/wrong sounds, 0–100.
    pub sound_vol: f64,
}

impl Default for TypingOpts {
    fn default() -> Self {
        TypingOpts {
            submit: "never".into(),
            mistake_ms: 500.0,
            requeue: true,
            mark: false,
            progress: true,
            party: true,
            font: "hand".into(),
            voice: true,
            voice_vol: 70.0,
            sound_vol: 40.0,
        }
    }
}

/// A kana missed in a session, and how many times.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TypingMiss {
    pub k: String,
    pub n: f64,
}

/// One finished (or stopped) session of 打 Kana digitado.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct TypingSession {
    /// Start time as text: unique, so two PCs' histories join without duplicates.
    pub id: String,
    pub at: f64,
    /// classic | custom | weak
    pub mode: String,
    /// h | k | hk
    pub script: String,
    /// Signature of the kana chosen (sessions with the same key compare times).
    pub key: String,
    /// Kana in the queue at the start.
    pub total: f64,
    /// Answers given (a requeued kana counts again).
    pub answered: f64,
    pub correct: f64,
    /// Time spent answering (ms).
    pub ms: f64,
    /// The whole queue was answered.
    pub done: bool,
    pub miss: Vec<TypingMiss>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct TypingDoc {
    /// classic (all kana, the default) | custom (the kana chosen) | weak
    /// (the least mastered, the weakest twice). Empty = classic.
    pub mode: String,
    /// h | k | hk (empty = hiragana)
    pub script: String,
    /// Hiragana of the chosen kana (empty = the default choice).
    pub sel: Vec<String>,
    pub opts: TypingOpts,
    pub hist: Vec<TypingSession>,
}

impl KanaDoc {
    /// `kanaStrength(k)`.
    pub fn strength(&self, k: &str) -> f64 {
        match self.s.get(k) {
            Some(s) if s.len() >= 2 && s[0] >= 2.0 => s[1] / s[0],
            _ => 0.0,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MinedItem {
    #[serde(deserialize_with = "de::string_any")]
    pub id: String,
    #[serde(deserialize_with = "de::string_any")]
    pub front: String,
    #[serde(deserialize_with = "de::string_any")]
    pub reading: String,
    #[serde(deserialize_with = "de::string_any")]
    pub meaning: String,
    #[serde(deserialize_with = "de::string_any")]
    pub sentence: String,
    #[serde(deserialize_with = "de::string_any")]
    pub source: String,
    #[serde(deserialize_with = "de::string_any", skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(deserialize_with = "de::f64_any")]
    pub added: f64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Mined {
    #[serde(deserialize_with = "de::vec_lossy")]
    pub list: Vec<MinedItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub u: Option<f64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
