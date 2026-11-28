//! 📊 Maestria dos kana: how well each kana is known, overall and per game,
//! from the answers the kana games record (`KanaDoc.s` and `KanaDoc.m`).
//! Levels: novo, fraco, quase lá, dominado. The weak ones feed the Reforço
//! mode of 打 Kana digitado.

use crate::app::{go, open_modal, stat_tile};
use crate::jp::{kana_by, to_kata, KanaItem};
use crate::store;
use crate::util::esc;
use crate::views::digitar::GROUPS;
use leptos::prelude::*;
use serde_json::json;

/// Games that record kana answers: (id, name, timed).
pub const MODES: [(&str, &str, bool); 5] = [
    ("type", "打 Kana digitado", true),
    ("flash", "⚡ Relâmpago", true),
    ("rain", "雨 Chuva de Kana", true),
    ("listen", "耳 Ouvido", false),
    ("write", "筆 Escrever kana", false),
];

/// Above this average (typing), a kana is not counted as mastered yet.
const SLOW_MS: f64 = 3000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    New,
    Weak,
    Close,
    Mastered,
}

impl Level {
    pub fn label(self) -> &'static str {
        match self {
            Level::New => "novo",
            Level::Weak => "fraco",
            Level::Close => "quase lá",
            Level::Mastered => "dominado",
        }
    }
    pub fn class(self) -> &'static str {
        match self {
            Level::New => "lv0",
            Level::Weak => "lv1",
            Level::Close => "lv2",
            Level::Mastered => "lv3",
        }
    }
}

/// From [attempts, correct, avg ms] (the last ~30 answers). Accuracy is
/// smoothed so one lucky answer is not "mastered"; `typed_ms` is the typing
/// time when known (too slow is not mastered yet).
pub fn level_of(v: Option<&Vec<f64>>, typed_ms: Option<f64>) -> Level {
    let Some(v) = v.filter(|v| v.len() >= 2 && v[0] > 0.0) else { return Level::New };
    let (n, c) = (v[0], v[1]);
    let acc = (c + 1.0) / (n + 2.0);
    let slow = typed_ms.map(|t| t > SLOW_MS).unwrap_or(false);
    if n >= 5.0 && acc >= 0.85 && !slow {
        Level::Mastered
    } else if acc >= 0.65 {
        Level::Close
    } else {
        Level::Weak
    }
}

/// Hiragana of the four groups (gojūon, dakuon, yōon, dakuon yōon).
pub fn base_kana() -> Vec<&'static str> {
    GROUPS.iter().flat_map(|g| g.3.iter().flat_map(|r| r.iter().copied())).filter(|c| !c.is_empty()).collect()
}

/// The kana of the four groups in a script: h, k or hk (both).
pub fn script_kana(script: &str) -> Vec<String> {
    let mut out = Vec::new();
    for h in base_kana() {
        if script != "k" {
            out.push(h.to_string());
        }
        if script == "k" || script == "hk" {
            out.push(to_kata(h));
        }
    }
    out
}

/// A kana's numbers (overall or in one game) and its level.
pub fn kana_level(k: &str, mode: &str) -> (Level, Option<Vec<f64>>) {
    store::read(|s| {
        if mode.is_empty() {
            let v = s.ks.s.get(k).cloned();
            let typed = s.ks.m.get("type").and_then(|m| m.get(k)).and_then(|v| v.get(2).copied()).filter(|t| *t > 0.0);
            (level_of(v.as_ref(), typed), v)
        } else {
            let v = s.ks.m.get(mode).and_then(|m| m.get(k)).cloned();
            let timed = MODES.iter().any(|m| m.0 == mode && m.2);
            let typed = if timed { v.as_ref().and_then(|v| v.get(2).copied()).filter(|t| *t > 0.0) } else { None };
            (level_of(v.as_ref(), typed), v)
        }
    })
}

/// Reforço: the weak kana twice and the "quase lá" once (overall levels).
pub fn weak_queue(script: &str) -> Vec<KanaItem> {
    let mut out = Vec::new();
    for k in script_kana(script) {
        let times = match kana_level(&k, "").0 {
            Level::Weak => 2,
            Level::Close => 1,
            _ => 0,
        };
        if let Some(x) = kana_by(&k) {
            for _ in 0..times {
                out.push(x.clone());
            }
        }
    }
    out
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub new: usize,
    pub weak: usize,
    pub close: usize,
    pub mastered: usize,
}

impl Counts {
    pub fn total(&self) -> usize {
        self.new + self.weak + self.close + self.mastered
    }
}

pub fn counts(list: &[String], mode: &str) -> Counts {
    let mut c = Counts::default();
    for k in list {
        match kana_level(k, mode).0 {
            Level::New => c.new += 1,
            Level::Weak => c.weak += 1,
            Level::Close => c.close += 1,
            Level::Mastered => c.mastered += 1,
        }
    }
    c
}

fn pct(v: &[f64]) -> f64 {
    if v.len() >= 2 && v[0] > 0.0 {
        (v[1] / v[0] * 100.0).round()
    } else {
        0.0
    }
}

/// Per-game numbers of one kana, in a modal.
fn detail(k: String) {
    let r = kana_by(&k).map(|x| x.r.clone()).unwrap_or_default();
    let title = format!("{} · {}", esc(&k), esc(&r));
    open_modal(&title, false, move || {
        let (lv, all) = kana_level(&k, "");
        let rows = MODES
            .iter()
            .map(|(id, name, timed)| {
                let (l, v) = kana_level(&k, id);
                let text = match &v {
                    Some(v) if v[0] > 0.0 => {
                        let t = if *timed && v.get(2).copied().unwrap_or(0.0) > 0.0 {
                            format!(" · {:.1} s", v[2] / 1000.0)
                        } else {
                            String::new()
                        };
                        format!("{} de {} certas ({}%){t}", v[1], v[0], pct(v))
                    }
                    _ => "ainda não apareceu".to_string(),
                };
                view! {
                    <div class="row-between mq-line">
                        <span>{*name}</span>
                        <span class="row"><span class="small">{text}</span><span class=format!("pill {}", l.class())>{l.label()}</span></span>
                    </div>
                }
            })
            .collect_view();
        let all_text = match &all {
            Some(v) if v[0] > 0.0 => format!("Nas últimas {} respostas em todos os jogos: {}% certas.", v[0], pct(v)),
            _ => "Ainda sem respostas.".to_string(),
        };
        let say = k.clone();
        view! {
            <div class="stack">
                <div class="row">
                    <span class="mq-big" data-say=say>{k.clone()}</span>
                    <div class="stack"><span class=format!("pill {}", lv.class())>{format!("No geral: {}", lv.label())}</span><span class="small muted">{all_text}</span></div>
                </div>
                {rows}
            </div>
        }
        .into_any()
    });
}

#[component]
pub fn Mastery(back: Callback<()>) -> impl IntoView {
    let script = RwSignal::new("h".to_string());
    let mode = RwSignal::new(String::new());
    let scripts = [("h", "Hiragana"), ("k", "Katakana")]
        .into_iter()
        .map(|(v, l)| view! { <button aria-pressed=move || (script.get() == v).to_string() on:click=move |_| script.set(v.to_string())>{l}</button> })
        .collect_view();
    let modes = std::iter::once(("", "Todos os jogos"))
        .chain(MODES.iter().map(|m| (m.0, m.1)))
        .map(|(v, l)| view! { <button aria-pressed=move || (mode.get() == v).to_string() on:click=move |_| mode.set(v.to_string())>{l}</button> })
        .collect_view();
    let summary = move || {
        let md = mode.get();
        let list = script_kana(&script.get());
        let c = counts(&list, &md);
        let tiles = [
            stat_tile(&c.mastered.to_string(), "dominados"),
            stat_tile(&c.close.to_string(), "quase lá"),
            stat_tile(&c.weak.to_string(), "fracos"),
            stat_tile(&c.new.to_string(), "ainda não vistos"),
        ]
        .concat();
        let share = if c.total() > 0 { c.mastered as f64 / c.total() as f64 * 100.0 } else { 0.0 };
        view! {
            <div class="stats" inner_html=tiles></div>
            <div class="stack">
                <div class="row-between small"><span>{format!("{} de {} kana dominados", c.mastered, c.total())}</span><b>{format!("{share:.0}%")}</b></div>
                <div class="bar" style="--lc:var(--ok)"><i style=format!("width:{share:.1}%")></i></div>
            </div>
        }
    };
    let tables = move || {
        let md = mode.get();
        let sc = script.get();
        GROUPS
            .iter()
            .map(|(_, label, cols, rows)| {
                let cells = rows
                    .iter()
                    .flat_map(|r| r.iter().copied())
                    .map(|h| {
                        if h.is_empty() {
                            return view! { <span></span> }.into_any();
                        }
                        let k = if sc == "k" { to_kata(h) } else { h.to_string() };
                        let (lv, v) = kana_level(&k, &md);
                        let r = kana_by(&k).map(|x| x.r.clone()).unwrap_or_default();
                        let sub = match &v {
                            Some(v) if v[0] > 0.0 => format!("{} · {}%", r, pct(v)),
                            _ => r,
                        };
                        let k2 = k.clone();
                        view! {
                            <button class=format!("mq-cell {}", lv.class()) title=lv.label() on:click=move |_| detail(k2.clone())>
                                <span class="a">{k}</span><span class="b">{sub}</span>
                            </button>
                        }
                        .into_any()
                    })
                    .collect_view();
                view! {
                    <div class="tk-group">
                        <b>{*label}</b>
                        <div class="mq-grid" style=format!("--cols:{cols}")>{cells}</div>
                    </div>
                }
            })
            .collect_view()
    };
    let per_game = move || {
        let sc = script.get();
        let list = script_kana(&sc);
        let rows = MODES
            .iter()
            .map(|(id, name, _)| {
                let (n, c, seen) = store::read(|s| {
                    let m = s.ks.m.get(*id);
                    let mut n = 0.0;
                    let mut c = 0.0;
                    let mut seen = 0;
                    for k in &list {
                        if let Some(v) = m.and_then(|m| m.get(k)).filter(|v| v.len() >= 2 && v[0] > 0.0) {
                            n += v[0];
                            c += v[1];
                            seen += 1;
                        }
                    }
                    (n, c, seen)
                });
                let cnt = counts(&list, id);
                let acc = if n > 0.0 { format!("{:.0}%", c / n * 100.0) } else { "—".into() };
                view! {
                    <div class="row-between mq-line">
                        <b>{*name}</b>
                        <span class="small">{format!("{seen} kana vistos · {acc} de acerto · {} dominados", cnt.mastered)}</span>
                    </div>
                }
            })
            .collect_view();
        view! { <div class="stack">{rows}</div> }
    };
    let weak_n = move || {
        let sc = script.get();
        mode.get();
        weak_queue(&sc).len()
    };
    view! {
        <div class="row-between">
            <button class="btn ghost sm" on:click=move |_| back.run(())>"← Jogos"</button>
            <h2>"📊 Maestria dos kana"</h2>
            <div></div>
        </div>
        <div class="card stack">
            <p class="muted">"Cada kana ganha um nível pelas suas últimas respostas: "<b>"dominado"</b>" (5 ou mais respostas, quase todas certas e, no Kana digitado, em menos de 3 s), "<b>"quase lá"</b>", "<b>"fraco"</b>" ou "<b>"ainda não visto"</b>". O Reforço do Kana digitado traz os fracos duas vezes e os quase lá uma vez. Toque num kana para ver em qual jogo ele vai bem ou mal."</p>
            <div class="row">
                <div class="seg" role="group" aria-label="Escrita">{scripts}</div>
            </div>
            <div class="seg mq-modes" role="group" aria-label="Jogo">{modes}</div>
            {summary}
            <div class="row mq-legend small">
                <span class="mq-dot lv3"></span>"dominado"<span class="mq-dot lv2"></span>"quase lá"<span class="mq-dot lv1"></span>"fraco"<span class="mq-dot lv0"></span>"ainda não visto"
            </div>
            <div class="tk-groups">{tables}</div>
            <div class="row">
                <button class="btn primary" on:click=move |_| go("jogos", Some(json!({"game": "type", "kana": "mode:weak"})))>{move || format!("Treinar o Reforço ({} kana)", weak_n())}</button>
                <button class="btn" on:click=move |_| go("jogos", Some(json!({"game": "type", "kana": "mode:classic"})))>"Jogar o Clássico (todos)"</button>
            </div>
        </div>
        <div class="card stack">
            <h2>"Por jogo"</h2>
            {per_game}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_from_recent_answers() {
        assert_eq!(level_of(None, None), Level::New);
        assert_eq!(level_of(Some(&vec![0.0, 0.0, 0.0]), None), Level::New);
        assert_eq!(level_of(Some(&vec![5.0, 5.0, 900.0]), Some(900.0)), Level::Mastered);
        assert_eq!(level_of(Some(&vec![5.0, 5.0, 0.0]), Some(4200.0)), Level::Close, "too slow to type");
        assert_eq!(level_of(Some(&vec![3.0, 3.0, 0.0]), None), Level::Close, "not enough answers yet");
        assert_eq!(level_of(Some(&vec![10.0, 6.0, 0.0]), None), Level::Weak);
        assert_eq!(level_of(Some(&vec![2.0, 0.0, 0.0]), None), Level::Weak);
        assert_eq!(level_of(Some(&vec![20.0, 18.0, 0.0]), None), Level::Mastered);
    }

    #[test]
    fn kana_lists_per_script() {
        assert_eq!(base_kana().len(), 104);
        assert_eq!(script_kana("h").len(), 104);
        assert_eq!(script_kana("k").len(), 104);
        assert_eq!(script_kana("hk").len(), 208);
        assert!(script_kana("k").iter().all(|k| kana_by(k).map(|x| x.script == 'k').unwrap_or(false)));
    }
}
