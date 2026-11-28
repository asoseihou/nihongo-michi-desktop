//! 打 Kana digitado: a kana is shown, you type its romaji. You pick the kana
//! (hiragana, katakana or both; gojūon, dakuon, yōon, dakuon yōon, one by
//! one), answer the whole shuffled queue, and see the time, the misses and
//! the slowest kana at the end. Missed kana come back later in the queue.

use crate::app::{stat_tile, toast};
use crate::docs::{TypingDoc, TypingMiss, TypingOpts, TypingSession};
use crate::jp::{kana_by, to_kata, KanaItem};
use crate::store;
use crate::util::{ev_checked, ev_value, rand, shuffle};
use crate::views::jogos::{game_done, kana_stat};
use leptos::html::{Div, Input};
use leptos::prelude::*;
use std::cell::RefCell;
use std::collections::BTreeMap;

pub const TITLE: &str = "打 Kana digitado";

/* ---------------- kana groups ---------------- */

type Rows = &'static [&'static [&'static str]];

/// (id, label, columns, rows). "" is an empty cell (keeps the gojūon table shape).
pub const GROUPS: [(&str, &str, usize, Rows); 4] = [
    (
        "gojuon",
        "Gojūon",
        5,
        &[
            &["あ", "い", "う", "え", "お"],
            &["か", "き", "く", "け", "こ"],
            &["さ", "し", "す", "せ", "そ"],
            &["た", "ち", "つ", "て", "と"],
            &["な", "に", "ぬ", "ね", "の"],
            &["は", "ひ", "ふ", "へ", "ほ"],
            &["ま", "み", "む", "め", "も"],
            &["や", "", "ゆ", "", "よ"],
            &["ら", "り", "る", "れ", "ろ"],
            &["わ", "", "", "", "を"],
            &["ん", "", "", "", ""],
        ],
    ),
    (
        "dakuon",
        "Dakuon",
        5,
        &[
            &["が", "ぎ", "ぐ", "げ", "ご"],
            &["ざ", "じ", "ず", "ぜ", "ぞ"],
            &["だ", "ぢ", "づ", "で", "ど"],
            &["ば", "び", "ぶ", "べ", "ぼ"],
            &["ぱ", "ぴ", "ぷ", "ぺ", "ぽ"],
        ],
    ),
    (
        "yoon",
        "Yōon",
        3,
        &[
            &["きゃ", "きゅ", "きょ"],
            &["しゃ", "しゅ", "しょ"],
            &["ちゃ", "ちゅ", "ちょ"],
            &["にゃ", "にゅ", "にょ"],
            &["ひゃ", "ひゅ", "ひょ"],
            &["みゃ", "みゅ", "みょ"],
            &["りゃ", "りゅ", "りょ"],
        ],
    ),
    (
        "dyoon",
        "Dakuon Yōon",
        3,
        &[&["ぎゃ", "ぎゅ", "ぎょ"], &["じゃ", "じゅ", "じょ"], &["びゃ", "びゅ", "びょ"], &["ぴゃ", "ぴゅ", "ぴょ"]],
    ),
];

fn cells(rows: Rows) -> impl Iterator<Item = &'static str> {
    rows.iter().flat_map(|r| r.iter().copied()).filter(|c| !c.is_empty())
}

/// Gojūon and dakuon, as the game starts the first time.
pub fn default_sel() -> Vec<String> {
    cells(GROUPS[0].3).chain(cells(GROUPS[1].3)).map(str::to_string).collect()
}

/// Same kana and script → same key (the best time is kept per key).
pub fn sel_key(script: &str, sel: &[String]) -> String {
    let mut v: Vec<&str> = sel.iter().map(String::as_str).collect();
    v.sort_unstable();
    v.dedup();
    let text = format!("{script}|{}", v.join(","));
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn script_or_default(s: &str) -> &str {
    match s {
        "k" | "hk" => s,
        _ => "h",
    }
}

/// The kana to ask, in hiragana, katakana or both (each chosen kana twice).
pub fn build_queue(script: &str, sel: &[String]) -> Vec<KanaItem> {
    let script = script_or_default(script);
    let mut out = Vec::new();
    for h in sel {
        if script != "k" {
            if let Some(x) = kana_by(h) {
                out.push(x.clone());
            }
        }
        if script != "h" {
            if let Some(x) = kana_by(&to_kata(h)) {
                out.push(x.clone());
            }
        }
    }
    out
}

pub fn accepted(x: &KanaItem, typed: &str) -> bool {
    x.alts.iter().any(|a| a == typed)
}

/// The letters typed so far can still become a right answer.
pub fn possible(x: &KanaItem, typed: &str) -> bool {
    x.alts.iter().any(|a| a.starts_with(typed))
}

/// Where a missed kana goes back: 4 to 11 kana later (or at the end).
pub fn requeue_at(len: usize, r: f64) -> usize {
    (4 + (r * 8.0).floor() as usize).min(len)
}

pub fn fmt_time(ms: f64) -> String {
    let s = (ms / 1000.0).round().max(0.0) as i64;
    format!("{}:{:02}", s / 60, s % 60)
}

/* ---------------- session ---------------- */

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub k: String,
    pub r: String,
    pub typed: String,
    pub ok: bool,
    pub ms: f64,
}

#[derive(Clone)]
struct Item {
    x: KanaItem,
    font: &'static str,
}

/// The running session (main thread only, so a local stored value).
type Ses = StoredValue<Option<Session>, LocalStorage>;

struct Session {
    id: String,
    at: f64,
    /// classic | custom | weak
    mode: String,
    script: String,
    key: String,
    total: usize,
    queue: Vec<Item>,
    answers: Vec<Answer>,
    shown_at: f64,
    streak: u32,
    best_streak: u32,
    blocked_until: f64,
    counted: bool,
    no_voice_told: bool,
}

/// Per kana: (kana, romaji, misses, total ms, answers).
#[derive(Clone, Debug, PartialEq)]
pub struct KanaSum {
    pub k: String,
    pub r: String,
    pub misses: u32,
    pub ms: f64,
}

pub fn per_kana(answers: &[Answer]) -> Vec<KanaSum> {
    let mut m: BTreeMap<&str, KanaSum> = BTreeMap::new();
    let mut order: Vec<&str> = Vec::new();
    for a in answers {
        let e = m.entry(a.k.as_str()).or_insert_with(|| {
            order.push(a.k.as_str());
            KanaSum { k: a.k.clone(), r: a.r.clone(), misses: 0, ms: 0.0 }
        });
        if !a.ok {
            e.misses += 1;
        }
        e.ms += a.ms;
    }
    order.into_iter().filter_map(|k| m.get(k).cloned()).collect()
}

fn font_of(opts: &TypingOpts) -> &'static str {
    match opts.font.as_str() {
        "gothic" => "gothic",
        "random" => {
            if rand() < 0.5 {
                "hand"
            } else {
                "gothic"
            }
        }
        _ => "hand",
    }
}

fn new_session(mode: &str, script: &str, sel: &[String], only: Option<Vec<KanaItem>>, opts: &TypingOpts) -> Session {
    let list = only.unwrap_or_else(|| build_queue(script, sel));
    let now = js_sys::Date::now();
    let queue: Vec<Item> = shuffle(&list).into_iter().map(|x| Item { x, font: font_of(opts) }).collect();
    Session {
        id: format!("{}", now as u64),
        at: now,
        mode: mode.to_string(),
        script: script_or_default(script).to_string(),
        key: sel_key(script_or_default(script), sel),
        total: queue.len(),
        queue,
        answers: Vec::new(),
        shown_at: now,
        streak: 0,
        best_streak: 0,
        blocked_until: 0.0,
        counted: false,
        no_voice_told: false,
    }
}

/* ---------------- stored doc ---------------- */

fn doc() -> TypingDoc {
    store::read(|s| s.ks.typing.clone()).unwrap_or_default()
}

fn save_doc(f: impl FnOnce(&mut TypingDoc)) {
    store::write(&["kana"], |s| f(s.ks.typing.get_or_insert_with(TypingDoc::default)));
}

/// classic | custom | weak (anything else is classic, the default).
pub fn mode_or_default(m: &str) -> &str {
    match m {
        "custom" | "weak" => m,
        _ => "classic",
    }
}

fn mode_label(m: &str) -> &'static str {
    match m {
        "custom" => "Personalizado",
        "weak" => "Reforço",
        _ => "Clássico",
    }
}

fn script_label(s: &str) -> &'static str {
    match s {
        "k" => "Katakana",
        "hk" => "Hiragana + Katakana",
        _ => "Hiragana",
    }
}

/* ---------------- sounds ---------------- */

thread_local! {
    static AC: RefCell<Option<web_sys::AudioContext>> = const { RefCell::new(None) };
}

/// A short blip (right) or buzz (wrong), made on the spot (no sound files).
fn beep(ok: bool, vol: f64) {
    if vol <= 0.0 {
        return;
    }
    AC.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = web_sys::AudioContext::new().ok();
        }
        let Some(ac) = c.as_ref() else { return };
        let (Ok(osc), Ok(gain)) = (ac.create_oscillator(), ac.create_gain()) else { return };
        let t = ac.current_time();
        let len = if ok { 0.16 } else { 0.26 };
        osc.set_type(if ok { web_sys::OscillatorType::Sine } else { web_sys::OscillatorType::Triangle });
        let f = osc.frequency();
        let _ = f.set_value_at_time(if ok { 880.0 } else { 220.0 }, t);
        let _ = f.linear_ramp_to_value_at_time(if ok { 1320.0 } else { 150.0 }, t + len * 0.6);
        let g = gain.gain();
        let _ = g.set_value_at_time((vol / 100.0 * 0.3) as f32, t);
        let _ = g.exponential_ramp_to_value_at_time(0.0001, t + len);
        let _ = osc.connect_with_audio_node(&gain);
        let _ = gain.connect_with_audio_node(&ac.destination());
        let _ = osc.start();
        let _ = osc.stop_with_when(t + len + 0.02);
    });
}

/// A small burst of dots around the kana.
fn party(layer: &web_sys::HtmlElement) {
    let doc = crate::util::document();
    let colors = ["#ffd54a", "#0a9a8f", "#f0569f", "#4aa6f0", "#6cc75a"];
    for i in 0..10 {
        let Ok(el) = doc.create_element("span") else { continue };
        let ang = (i as f64 / 10.0) * std::f64::consts::TAU + rand() * 0.5;
        let dist = 60.0 + rand() * 50.0;
        el.set_class_name("tk-spark");
        let _ = el.set_attribute(
            "style",
            &format!("--dx:{:.0}px;--dy:{:.0}px;--c:{}", ang.cos() * dist, ang.sin() * dist, colors[i % colors.len()]),
        );
        let _ = layer.append_child(&el);
        set_timeout(move || el.remove(), std::time::Duration::from_millis(750));
    }
}

/* ---------------- component ---------------- */

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Setup,
    Play,
    Summary,
    History,
}

fn head(back: Callback<()>, extra: AnyView) -> AnyView {
    view! {
        <div class="row-between">
            <button class="btn ghost sm" on:click=move |_| back.run(())>"← Jogos"</button>
            <h2>{TITLE}</h2>
            <div class="row">{extra}</div>
        </div>
    }
    .into_any()
}

#[component]
pub fn TypeKana(
    back: Callback<()>,
    /// `mode:weak` / `mode:classic` opens the setup on that mode (from Maestria).
    #[prop(optional)]
    start_mode: String,
) -> impl IntoView {
    let d = doc();
    let first_mode = start_mode.strip_prefix("mode:").map(str::to_string).unwrap_or_else(|| d.mode.clone());
    let mode = RwSignal::new(mode_or_default(&first_mode).to_string());
    let script = RwSignal::new(script_or_default(&d.script).to_string());
    let sel = RwSignal::new(if d.sel.is_empty() { default_sel() } else { d.sel.clone() });
    let opts = RwSignal::new(d.opts.clone());
    let phase = RwSignal::new(Phase::Setup);
    let show_opts = RwSignal::new(false);
    let ses: Ses = StoredValue::new_local(None);

    let start = {
        move |only: Option<Vec<KanaItem>>| {
            let md = mode.get_untracked();
            let sc = script.get_untracked();
            let (sel_now, only) = match (md.as_str(), only) {
                (_, Some(o)) => (sel.get_untracked(), Some(o)),
                ("classic", None) => {
                    (crate::views::maestria::base_kana().iter().map(|k| k.to_string()).collect(), None)
                }
                ("weak", None) => (Vec::new(), Some(crate::views::maestria::weak_queue(&sc))),
                _ => (sel.get_untracked(), None),
            };
            let s = new_session(&md, &sc, &sel_now, only, &opts.get_untracked());
            if s.queue.is_empty() {
                toast(
                    if md == "weak" {
                        "Nada para reforçar ainda: jogue o Clássico e os kana fracos aparecem aqui."
                    } else {
                        "Marque pelo menos um kana."
                    },
                    "",
                );
                return;
            }
            ses.set_value(Some(s));
            show_opts.set(false);
            phase.set(Phase::Play);
        }
    };

    move || match phase.get() {
        Phase::Setup => {
            setup_view(mode, script, sel, opts, show_opts, phase, back, Callback::new(move |_| start(None)))
        }
        Phase::Play => play_view(ses, opts, show_opts, phase, back),
        Phase::Summary => summary_view(ses, phase, back, Callback::new(move |only| start(only))),
        Phase::History => history_view(phase, back),
    }
}

/* ---------------- setup ---------------- */

#[allow(clippy::too_many_arguments)]
fn setup_view(
    mode: RwSignal<String>,
    script: RwSignal<String>,
    sel: RwSignal<Vec<String>>,
    opts: RwSignal<TypingOpts>,
    show_opts: RwSignal<bool>,
    phase: RwSignal<Phase>,
    back: Callback<()>,
    start: Callback<()>,
) -> AnyView {
    let set_sel = move |f: &dyn Fn(&mut Vec<String>)| {
        let mut v = sel.get_untracked();
        f(&mut v);
        let v2 = v.clone();
        sel.set(v);
        save_doc(|d| d.sel = v2);
    };
    let scripts = [("h", "Hiragana"), ("k", "Katakana"), ("hk", "Ambos")]
        .into_iter()
        .map(|(v, l)| {
            view! { <button aria-pressed=move || (script.get() == v).to_string() on:click=move |_| {
                script.set(v.to_string());
                save_doc(|d| d.script = v.to_string());
            }>{l}</button> }
        })
        .collect_view();
    let groups = GROUPS
        .iter()
        .map(|(gid, label, cols, rows)| {
            let all: Vec<&'static str> = cells(rows).collect();
            let all2 = all.clone();
            let count = Memo::new(move |_| {
                let s = sel.get();
                all2.iter().filter(|k| s.iter().any(|x| x == *k)).count()
            });
            let all3 = all.clone();
            let toggle_all = move |_| {
                let on = sel.get_untracked().iter().filter(|x| all3.contains(&x.as_str())).count() < all3.len();
                set_sel(&|v: &mut Vec<String>| {
                    v.retain(|x| !all3.contains(&x.as_str()));
                    if on {
                        v.extend(all3.iter().map(|k| k.to_string()));
                    }
                });
            };
            let n = all.len();
            let grid = rows
                .iter()
                .map(|row| {
                    let rk: Vec<&'static str> = row.iter().copied().filter(|c| !c.is_empty()).collect();
                    let rk2 = rk.clone();
                    let rk3 = rk.clone();
                    let row_btn = view! {
                        <button class="tk-row" title="Marcar a linha toda"
                            class:all=move || { let s = sel.get(); rk2.iter().all(|k| s.iter().any(|x| x == k)) }
                            on:click=move |_| {
                                let on = !rk3.iter().all(|k| sel.get_untracked().iter().any(|x| x == k));
                                set_sel(&|v: &mut Vec<String>| {
                                    v.retain(|x| !rk3.contains(&x.as_str()));
                                    if on { v.extend(rk3.iter().map(|k| k.to_string())); }
                                });
                            }>
                            {move || { let s = sel.get(); let c = rk.iter().filter(|k| s.iter().any(|x| x == *k)).count(); if c == rk.len() { "●" } else if c == 0 { "○" } else { "◐" } }}
                        </button>
                    };
                    let cells_v = row
                        .iter()
                        .map(|&k| {
                            if k.is_empty() {
                                return view! { <span></span> }.into_any();
                            }
                            let kata = to_kata(k);
                            let r = kana_by(k).map(|x| x.r.clone()).unwrap_or_default();
                            view! {
                                <button class="tk-cell" class:on=move || sel.get().iter().any(|x| x == k)
                                    on:click=move |_| set_sel(&|v: &mut Vec<String>| {
                                        if let Some(i) = v.iter().position(|x| x == k) { v.remove(i); } else { v.push(k.to_string()); }
                                    })>
                                    {move || {
                                        let sc = script.get();
                                        let big = if sc == "k" { kata.clone() } else { k.to_string() };
                                        let small = if sc == "hk" { format!("{} · {}", kata, r) } else { r.clone() };
                                        view! { <span class="a">{big}</span><span class="b">{small}</span> }
                                    }}
                                </button>
                            }
                            .into_any()
                        })
                        .collect_view();
                    view! { {row_btn}{cells_v} }
                })
                .collect_view();
            view! {
                <div class="tk-group">
                    <div class="row-between">
                        <b>{*label}</b>
                        <span class="row">
                            <span class="tiny faint">{move || format!("{}/{}", count.get(), n)}</span>
                            <button class="btn sm ghost" on:click=toggle_all>{move || if count.get() == n { "Desmarcar" } else { "Marcar todos" }}</button>
                        </span>
                    </div>
                    <div class="tk-grid" style=format!("--cols:{cols}") data-group=*gid>{grid}</div>
                </div>
            }
        })
        .collect_view();
    let hist_n = doc().hist.len();
    let n_kana = move || {
        let sc = script.get();
        let k = match mode.get().as_str() {
            "weak" => return crate::views::maestria::weak_queue(&sc).len(),
            "custom" => sel.get().len(),
            _ => crate::views::maestria::base_kana().len(),
        };
        if sc == "hk" {
            k * 2
        } else {
            k
        }
    };
    let modes = [("classic", "Clássico · todos"), ("custom", "Personalizado"), ("weak", "Reforço")]
        .into_iter()
        .map(|(v, l)| {
            view! { <button aria-pressed=move || (mode.get() == v).to_string() on:click=move |_| {
                mode.set(v.to_string());
                save_doc(|d| d.mode = v.to_string());
            }>{l}</button> }
        })
        .collect_view();
    let mode_text = move || {
        match mode.get().as_str() {
        "custom" => "Só os kana que você marcar abaixo, um por um ou por linha.",
        "weak" => "Os kana que você menos domina, pelo seu histórico em todos os jogos: os fracos aparecem duas vezes e os quase lá uma vez. Veja tudo em Jogos → Maestria.",
        _ => "O teste geral: todos os kana dos quatro grupos (Gojūon, Dakuon, Yōon e Dakuon Yōon) na escrita escolhida. Cada resposta entra na sua Maestria.",
    }
    };
    view! {
        {head(back, view! { <span></span> }.into_any())}
        <div class="card stack">
            <p class="muted">"Aparece um kana, você digita o romaji (shi ou si, tsu ou tu, n ou nn… valem). A rodada acaba quando você responder todos os kana da fila; os que você errar voltam mais adiante. No fim: o tempo da rodada, os erros e os mais demorados. Cada resposta entra na sua Maestria dos kana."</p>
            <div class="row"><b>"Modo"</b><div class="seg" role="group" aria-label="Modo">{modes}</div></div>
            <div class="small muted">{mode_text}</div>
            <div class="row"><b>"Quero praticar…"</b><div class="seg" role="group" aria-label="Escrita">{scripts}</div></div>
            <div class="tk-groups" style:display=move || if mode.get() == "custom" { "" } else { "none" }>{groups}</div>
            <div class="row">
                <button class="btn primary" on:click=move |_| start.run(())>{move || format!("▶ Começar · {} kana", n_kana())}</button>
                <button class="btn" aria-pressed=move || show_opts.get().to_string() on:click=move |_| show_opts.update(|v| *v = !*v)>"⚙ Opções"</button>
                {(hist_n > 0).then(|| view! { <button class="btn ghost" on:click=move |_| phase.set(Phase::History)>{format!("Histórico ({hist_n})")}</button> })}
            </div>
        </div>
        {move || show_opts.get().then(|| options_card(opts))}
    }
    .into_any()
}

/* ---------------- options ---------------- */

fn set_opts(opts: RwSignal<TypingOpts>, f: impl FnOnce(&mut TypingOpts)) {
    let mut o = opts.get_untracked();
    f(&mut o);
    let o2 = o.clone();
    opts.set(o);
    save_doc(|d| d.opts = o2);
}

fn options_card(opts: RwSignal<TypingOpts>) -> AnyView {
    let submit = [("never", "Com Enter ou espaço"), ("correct", "Assim que acertar"), ("always", "Sempre sozinho")]
        .into_iter()
        .map(|(v, l)| {
            view! { <button aria-pressed=move || (opts.get().submit == v).to_string() on:click=move |_| set_opts(opts, |o| o.submit = v.to_string())>{l}</button> }
        })
        .collect_view();
    let fonts = [("hand", "Manuscrita"), ("gothic", "Gótica"), ("random", "Alternar")]
        .into_iter()
        .map(|(v, l)| {
            view! { <button aria-pressed=move || (opts.get().font == v).to_string() on:click=move |_| set_opts(opts, |o| o.font = v.to_string())>{l}</button> }
        })
        .collect_view();
    let o = opts.get_untracked();
    view! {
        <div class="card stack">
            <h2>"Opções"</h2>
            <div class="stack">
                <b class="small">"Enviar a resposta"</b>
                <div class="seg" role="group" aria-label="Enviar a resposta">{submit}</div>
                <span class="tiny faint">{move || match opts.get().submit.as_str() {
                    "correct" => "Envia assim que o que você digitou for uma resposta certa; para errar de propósito, aperte Enter.",
                    "always" => "Envia quando acerta e também quando as letras já não levam à resposta (o erro aparece na hora).",
                    _ => "Você confere antes: Enter ou espaço envia.",
                }}</span>
                {move || (opts.get().submit == "always").then(|| view! {
                    <label class="small">{move || format!("Pausa depois do erro: {} ms", opts.get().mistake_ms)}
                        <input type="range" min="0" max="2000" step="100" prop:value=opts.get_untracked().mistake_ms.to_string()
                            on:change=move |ev| { let v = ev_value(&ev).parse::<f64>().unwrap_or(500.0); set_opts(opts, |o| o.mistake_ms = v.clamp(0.0, 2000.0)); }/>
                    </label>
                })}
            </div>
            <label class="switch"><input type="checkbox" prop:checked=o.requeue on:change=move |ev| { let v = ev_checked(&ev); set_opts(opts, |o| o.requeue = v); }/>" Errou? O kana volta mais adiante na fila"</label>
            <label class="switch"><input type="checkbox" prop:checked=o.mark prop:disabled=move || opts.get().submit == "always"
                on:change=move |ev| { let v = ev_checked(&ev); set_opts(opts, |o| o.mark = v); }/>" Mostrar ✗ quando as letras já não levam à resposta"</label>
            <label class="switch"><input type="checkbox" prop:checked=o.progress on:change=move |ev| { let v = ev_checked(&ev); set_opts(opts, |o| o.progress = v); }/>" Barra de progresso"</label>
            <label class="switch"><input type="checkbox" prop:checked=o.party on:change=move |ev| { let v = ev_checked(&ev); set_opts(opts, |o| o.party = v); }/>" Festa a cada acerto"</label>
            <div class="row"><b class="small">"Fonte do kana"</b><div class="seg" role="group" aria-label="Fonte do kana">{fonts}</div></div>
            <label class="switch"><input type="checkbox" prop:checked=o.voice on:change=move |ev| { let v = ev_checked(&ev); set_opts(opts, |o| o.voice = v); }/>" Ler o kana em voz alta depois de cada resposta"</label>
            <div class="grid2">
                <label class="small">"Volume da voz"
                    <input type="range" min="0" max="100" step="5" prop:value=o.voice_vol.to_string()
                        on:change=move |ev| { let v = ev_value(&ev).parse::<f64>().unwrap_or(70.0); set_opts(opts, |o| o.voice_vol = v); }/>
                </label>
                <label class="small">"Volume dos sons de acerto e erro"
                    <input type="range" min="0" max="100" step="5" prop:value=o.sound_vol.to_string()
                        on:change=move |ev| { let v = ev_value(&ev).parse::<f64>().unwrap_or(40.0); set_opts(opts, |o| o.sound_vol = v); beep(true, v); }/>
                </label>
            </div>
        </div>
    }
    .into_any()
}

/* ---------------- play ---------------- */

fn play_view(
    ses: Ses,
    opts: RwSignal<TypingOpts>,
    show_opts: RwSignal<bool>,
    phase: RwSignal<Phase>,
    back: Callback<()>,
) -> AnyView {
    let input = NodeRef::<Input>::new();
    let layer = NodeRef::<Div>::new();
    let rev = RwSignal::new(0u64);
    let typed = RwSignal::new(String::new());
    let last = RwSignal::new(None::<Answer>);
    let blocked = RwSignal::new(false);
    let now = RwSignal::new(js_sys::Date::now());
    let h = set_interval_with_handle(move || now.set(js_sys::Date::now()), std::time::Duration::from_millis(500)).ok();
    on_cleanup(move || {
        if let Some(h) = h {
            h.clear();
        }
    });
    let focus = move || {
        if let Some(i) = input.get_untracked() {
            let _ = i.focus();
        }
    };
    set_timeout(focus, std::time::Duration::from_millis(60));

    let submit = {
        move |raw: String| {
            let o = opts.get_untracked();
            let t = js_sys::Date::now();
            let v = raw.trim().to_lowercase();
            let step = ses.try_update_value(|g| {
                let s = g.as_mut()?;
                if v.is_empty() || t < s.blocked_until || s.queue.is_empty() {
                    return None;
                }
                let cur = s.queue.remove(0);
                let ok = accepted(&cur.x, &v);
                let ms = t - s.shown_at;
                let a = Answer { k: cur.x.k.clone(), r: cur.x.r.clone(), typed: v.clone(), ok, ms };
                s.answers.push(a.clone());
                kana_stat("type", &cur.x.k, ok, ms);
                if ok {
                    s.streak += 1;
                    s.best_streak = s.best_streak.max(s.streak);
                } else {
                    s.streak = 0;
                    if o.requeue {
                        let at = requeue_at(s.queue.len(), rand());
                        s.queue.insert(at, Item { x: cur.x.clone(), font: font_of(&o) });
                    }
                    if o.submit == "always" && o.mistake_ms > 0.0 {
                        s.blocked_until = t + o.mistake_ms;
                    }
                }
                s.shown_at = t;
                let finished = s.queue.is_empty();
                let mut tell_no_voice = false;
                if o.voice && !crate::tts::say_quiet(&cur.x.k, o.voice_vol / 100.0) && !s.no_voice_told {
                    s.no_voice_told = true;
                    tell_no_voice = true;
                }
                Some((a, finished, tell_no_voice))
            });
            let Some(Some((answer, finished, tell_no_voice))) = step else { return };
            if tell_no_voice {
                toast("Sem voz japonesa no Windows: a leitura em voz alta fica de fora (Ajustes → Voz japonesa).", "");
            }
            beep(answer.ok, o.sound_vol);
            if answer.ok && o.party {
                if let Some(l) = layer.get_untracked() {
                    party(&l.into());
                }
            }
            if !answer.ok && o.submit == "always" && o.mistake_ms > 0.0 {
                blocked.set(true);
                set_timeout(
                    move || {
                        if blocked.try_set(false).is_none() {
                            if let Some(i) = input.get_untracked() {
                                let _ = i.focus();
                            }
                        }
                    },
                    std::time::Duration::from_millis(o.mistake_ms as u64),
                );
            }
            last.set(Some(answer));
            typed.set(String::new());
            if let Some(i) = input.get_untracked() {
                i.set_value("");
            }
            rev.update(|r| *r += 1);
            if finished {
                set_timeout(
                    move || {
                        let _ = phase.try_set(Phase::Summary);
                    },
                    std::time::Duration::from_millis(350),
                );
            }
        }
    };

    let on_input = {
        let submit = submit.clone();
        move |ev: web_sys::Event| {
            let composing =
                wasm_bindgen::JsCast::dyn_ref::<web_sys::InputEvent>(&ev).map(|e| e.is_composing()).unwrap_or(false);
            if composing {
                return;
            }
            let raw = ev_value(&ev);
            if raw.contains(' ') {
                submit(raw.replace(' ', ""));
                return;
            }
            let v = raw.trim().to_lowercase();
            typed.set(v.clone());
            if v.is_empty() {
                return;
            }
            let o = opts.get_untracked();
            let Some((ok, can)) = ses.with_value(|g| {
                g.as_ref().and_then(|s| s.queue.first()).map(|c| (accepted(&c.x, &v), possible(&c.x, &v)))
            }) else {
                return;
            };
            if (o.submit != "never" && ok) || (o.submit == "always" && !can) {
                submit(raw);
            }
        }
    };
    let on_key = {
        let submit = submit.clone();
        move |e: web_sys::KeyboardEvent| {
            if e.is_composing() {
                return;
            }
            if e.key() == "Enter" || e.key() == " " {
                e.prevent_default();
                if let Some(i) = input.get_untracked() {
                    submit(i.value());
                }
            }
        }
    };

    let queue_strip = move || {
        rev.get();
        let (past, next): (Vec<Answer>, Vec<String>) = ses.with_value(|g| match g.as_ref() {
            Some(s) => (
                s.answers.iter().rev().take(5).cloned().collect::<Vec<_>>().into_iter().rev().collect(),
                s.queue.iter().skip(1).take(6).map(|it| it.x.k.clone()).collect(),
            ),
            None => (vec![], vec![]),
        });
        let past = past
            .into_iter()
            .map(|a| view! { <span class="tk-q" class:ok=a.ok class:bad=!a.ok title=format!("{} = {}", a.k, a.r)>{a.k.clone()}</span> })
            .collect_view();
        let next = next.into_iter().map(|k| view! { <span class="tk-q">{k}</span> }).collect_view();
        view! { {past}<span class="tk-q now">"▶"</span>{next} }
    };
    let big = move || {
        rev.get();
        let cur = ses.with_value(|g| g.as_ref().and_then(|s| s.queue.first().cloned()));
        match cur {
            Some(it) => {
                let fam = if it.font == "gothic" { "var(--f-jp)" } else { "var(--f-hand)" };
                view! { <div class="tk-kana" lang="ja" style=format!("font-family:{fam}")>{it.x.k}</div> }.into_any()
            }
            None => view! { <div class="tk-kana">"✓"</div> }.into_any(),
        }
    };
    let hud = move || {
        rev.get();
        let t = now.get();
        ses.with_value(|g| {
            let Some(s) = g.as_ref() else { return String::new() };
            let ok = s.answers.iter().filter(|a| a.ok).count();
            let bad = s.answers.len() - ok;
            let spent: f64 = s.answers.iter().map(|a| a.ms).sum::<f64>() + (t - s.shown_at).max(0.0);
            format!("✔ {ok}|✗ {bad}|⏱ {}|🔥 {}", fmt_time(spent), s.streak)
        })
    };
    let progress = move || {
        rev.get();
        ses.with_value(|g| {
            let Some(s) = g.as_ref() else { return 0.0 };
            let done = s.answers.len() as f64;
            let all = done + s.queue.len() as f64;
            if all > 0.0 {
                done / all * 100.0
            } else {
                0.0
            }
        })
    };
    let mark = move || {
        let v = typed.get();
        rev.get();
        let o = opts.get();
        if !o.mark || o.submit == "always" || v.is_empty() {
            return false;
        }
        ses.with_value(|g| g.as_ref().and_then(|s| s.queue.first()).map(|c| !possible(&c.x, &v)).unwrap_or(false))
    };
    let feedback = move || {
        last.get().map(|a| {
            if a.ok {
                view! { <div class="tk-fb ok">{format!("✓ {} = {}", a.k, a.r)}</div> }.into_any()
            } else {
                view! { <div class="tk-fb bad">{format!("✗ {} = {} · você digitou “{}”", a.k, a.r, a.typed)}</div> }
                    .into_any()
            }
        })
    };
    let hint = move || match opts.get().submit.as_str() {
        "never" => "Enter ou espaço envia.",
        "correct" => "Envia sozinho quando acerta; Enter envia do jeito que está.",
        _ => "Envia sozinho ao acertar e ao errar.",
    };
    let extra = view! {
        <button class="btn sm" aria-pressed=move || show_opts.get().to_string() on:click=move |_| show_opts.update(|v| *v = !*v)>"⚙"</button>
        <button class="btn sm" on:click=move |_| phase.set(Phase::Summary)>"Encerrar"</button>
    }
    .into_any();
    view! {
        {head(back, extra)}
        <div class="hud tk-hud">{move || hud().split('|').map(|p| view! { <span>{p.to_string()}</span> }).collect_view()}</div>
        {move || opts.get().progress.then(|| view! { <div class="bar"><i style=move || format!("width:{:.1}%", progress())></i></div> })}
        <div class="board tk-board" on:click=move |_| focus()>
            <div class="tk-party" node_ref=layer></div>
            <div class="tk-queue">{queue_strip}</div>
            {big}
            <div class="tk-fbline">{feedback}</div>
        </div>
        <div class="tk-in">
            <input type="text" node_ref=input autocomplete="off" autocapitalize="off" spellcheck="false" lang="en"
                placeholder="digite o romaji" aria-label="Romaji do kana" prop:disabled=move || blocked.get()
                on:input=on_input on:keydown=on_key/>
            <span class="tk-x" class:on=mark aria-hidden="true">"✗"</span>
        </div>
        <div class="tiny faint">{hint}" Use o teclado em letras latinas (sem o IME japonês)."</div>
        {move || show_opts.get().then(|| options_card(opts))}
    }
    .into_any()
}

/* ---------------- summary ---------------- */

fn record_session(s: &mut Session) -> (Option<f64>, bool) {
    let answered = s.answers.len();
    if answered == 0 {
        return (None, false);
    }
    let correct = s.answers.iter().filter(|a| a.ok).count();
    let ms: f64 = s.answers.iter().map(|a| a.ms).sum();
    let done = s.queue.is_empty();
    let miss: Vec<TypingMiss> = per_kana(&s.answers)
        .into_iter()
        .filter(|k| k.misses > 0)
        .map(|k| TypingMiss { k: k.k, n: k.misses as f64 })
        .collect();
    let entry = TypingSession {
        id: s.id.clone(),
        at: s.at,
        mode: s.mode.clone(),
        script: s.script.clone(),
        key: s.key.clone(),
        total: s.total as f64,
        answered: answered as f64,
        correct: correct as f64,
        ms,
        done,
        miss,
    };
    // Best finished time with the same choice, before this session.
    let prev_best = doc()
        .hist
        .iter()
        .filter(|h| h.done && h.key == s.key && h.id != s.id && h.ms > 0.0)
        .map(|h| h.ms)
        .fold(None, |a: Option<f64>, b| Some(a.map_or(b, |a| a.min(b))));
    save_doc(|d| {
        d.hist.retain(|h| h.id != entry.id);
        d.hist.push(entry);
        let n = d.hist.len();
        if n > 300 {
            d.hist.drain(0..n - 300);
        }
    });
    if !s.counted {
        s.counted = true;
        game_done((5.0 + correct as f64 / 2.0).min(40.0).round());
    }
    if s.mode == "weak" {
        return (None, false); // the queue changes every time: no record
    }
    let record = done && prev_best.map(|b| ms < b).unwrap_or(true);
    (prev_best, record)
}

fn chips(items: Vec<(String, String, bool)>) -> AnyView {
    let v = items
        .into_iter()
        .map(|(k, sub, bad)| {
            let say = k.clone();
            view! { <span class="tk-chip" class:bad=bad data-say=say><span class="k">{k}</span><span class="small">{sub}</span></span> }
        })
        .collect_view();
    view! { <div class="tk-chips">{v}</div> }.into_any()
}

fn summary_view(
    ses: Ses,
    phase: RwSignal<Phase>,
    back: Callback<()>,
    start: Callback<Option<Vec<KanaItem>>>,
) -> AnyView {
    let (prev_best, record) =
        ses.try_update_value(|g| g.as_mut().map(record_session)).flatten().unwrap_or((None, false));
    let body = ses.with_value(|g| g.as_ref().map(|s| summary_body(s, prev_best, record, phase, back, start)));
    body.unwrap_or_else(|| view! { {head(back, view! { <span></span> }.into_any())} }.into_any())
}

fn summary_body(
    s: &Session,
    prev_best: Option<f64>,
    record: bool,
    phase: RwSignal<Phase>,
    back: Callback<()>,
    start: Callback<Option<Vec<KanaItem>>>,
) -> AnyView {
    let answered = s.answers.len();
    let correct = s.answers.iter().filter(|a| a.ok).count();
    let ms: f64 = s.answers.iter().map(|a| a.ms).sum();
    let acc = if answered > 0 { (correct as f64 / answered as f64 * 100.0).round() } else { 0.0 };
    let per = per_kana(&s.answers);
    let distinct = per.len().max(1);
    let missed: Vec<KanaSum> = {
        let mut m: Vec<KanaSum> = per.iter().filter(|k| k.misses > 0).cloned().collect();
        m.sort_by(|a, b| b.misses.cmp(&a.misses));
        m
    };
    let mut slow = per.clone();
    slow.sort_by(|a, b| b.ms.partial_cmp(&a.ms).unwrap_or(std::cmp::Ordering::Equal));
    let first_try = per.iter().filter(|k| k.misses == 0).count();
    let left = s.queue.len();
    let done = left == 0;
    let retry: Vec<KanaItem> = missed.iter().filter_map(|m| kana_by(&m.k).cloned()).collect();
    let tiles = [
        stat_tile(&fmt_time(ms), "tempo da rodada"),
        stat_tile(&format!("{acc}%"), "precisão"),
        stat_tile(&format!("{correct}/{answered}"), "acertos"),
        stat_tile(&format!("{:.1} s", ms / 1000.0 / distinct as f64), "por kana"),
    ]
    .concat();
    let record_line = if !done {
        None
    } else if record && prev_best.is_some() {
        Some("🏆 Novo recorde de tempo com esta seleção!".to_string())
    } else if record {
        Some("🏁 Primeiro tempo com esta seleção: é o recorde a bater.".to_string())
    } else {
        prev_best.map(|b| format!("Recorde com esta seleção: {}", fmt_time(b)))
    };
    let slow_all: Vec<(String, String, bool)> =
        slow.iter().map(|k| (k.k.clone(), format!("{} · {:.1} s", k.r, k.ms / 1000.0), k.misses > 0)).collect();
    let show_all = RwSignal::new(false);
    let slow_n = slow_all.len();
    let missed_chips: Vec<(String, String, bool)> =
        missed.iter().map(|k| (k.k.clone(), format!("{} · ✗{}", k.r, k.misses), true)).collect();
    let best_streak = s.best_streak;
    view! {
        {head(back, view! { <span></span> }.into_any())}
        <div class="card stack">
            <div class="eyebrow">{if done { "Rodada completa 🎉" } else { "Rodada encerrada" }}</div>
            <div class="stats" inner_html=tiles></div>
            {record_line.map(|l| view! { <div class="banner ok"><span class="bico">"⏱"</span><div class="grow">{l}</div></div> })}
            {(!done).then(|| view! {
                <div class="banner warn"><span class="bico">"…"</span>
                    <div class="grow">{format!("Faltam {left} kana para fechar a fila.")}</div>
                    <button class="btn sm primary" on:click=move |_| phase.set(Phase::Play)>"Continuar"</button>
                </div>
            })}
            <div class="small muted">{format!("{first_try} de {} kana certos de primeira · maior sequência: {best_streak}", per.len())}</div>
            {(!missed_chips.is_empty()).then(|| view! { <div class="stack"><b>"Errados"</b>{chips(missed_chips)}</div> })}
            {(!slow_all.is_empty()).then(move || view! {
                <div class="stack"><b>"Mais demorados"</b>
                    {move || chips(if show_all.get() { slow_all.clone() } else { slow_all.iter().take(10).cloned().collect() })}
                    {(slow_n > 10).then(|| view! { <button class="btn sm ghost" on:click=move |_| show_all.update(|v| *v = !*v)>{move || if show_all.get() { "mostrar menos".to_string() } else { format!("mostrar mais {}", slow_n - 10) }}</button> })}
                </div>
            })}
            <div class="row">
                <button class="btn primary" on:click=move |_| start.run(None)>"Jogar de novo"</button>
                {(!retry.is_empty()).then(|| { let r = retry.clone(); view! { <button class="btn" on:click=move |_| start.run(Some(r.clone()))>{format!("Refazer os errados ({})", retry.len())}</button> } })}
                <button class="btn" on:click=move |_| phase.set(Phase::Setup)>"Trocar kana"</button>
                <button class="btn ghost" on:click=move |_| phase.set(Phase::History)>"Histórico"</button>
            </div>
        </div>
    }
    .into_any()
}

/* ---------------- history ---------------- */

fn history_view(phase: RwSignal<Phase>, back: Callback<()>) -> AnyView {
    let mut hist = doc().hist;
    hist.sort_by(|a, b| b.at.partial_cmp(&a.at).unwrap_or(std::cmp::Ordering::Equal));
    let n = hist.len();
    let rows = hist
        .into_iter()
        .take(60)
        .map(|h| {
            let when = michi_core::time::local(h.at).format("%d/%m %H:%M").to_string();
            let acc = if h.answered > 0.0 { (h.correct / h.answered * 100.0).round() } else { 0.0 };
            let miss: Vec<(String, String, bool)> =
                h.miss.iter().take(12).map(|m| (m.k.clone(), format!("✗{}", m.n), true)).collect();
            view! {
                <div class="stack tk-hist">
                    <div class="row-between">
                        <b>{format!("{when} · {} · {}", mode_label(mode_or_default(&h.mode)), script_label(&h.script))}</b>
                        <span class="small">{format!("{} kana · {acc}% · {}{}", h.total, fmt_time(h.ms), if h.done { "" } else { " · incompleta" })}</span>
                    </div>
                    {(!miss.is_empty()).then(|| chips(miss))}
                </div>
            }
        })
        .collect_view();
    view! {
        {head(back, view! { <button class="btn sm" on:click=move |_| phase.set(Phase::Setup)>"← Escolher kana"</button> }.into_any())}
        <div class="card stack">
            <h2>{format!("Histórico ({n})")}</h2>
            {if n == 0 { view! { <div class="small muted">"Nenhuma rodada ainda."</div> }.into_any() } else { view! { <div class="stack">{rows}</div> }.into_any() }}
        </div>
    }
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(k: &str) -> KanaItem {
        kana_by(k).cloned().unwrap()
    }

    #[test]
    fn default_choice_and_queue() {
        let sel = default_sel();
        assert_eq!(sel.len(), 46 + 25);
        assert_eq!(build_queue("h", &sel).len(), 71);
        assert_eq!(build_queue("k", &sel).len(), 71);
        assert_eq!(build_queue("hk", &sel).len(), 142);
        assert!(build_queue("k", &sel).iter().all(|x| x.script == 'k'));
        let all: Vec<String> = GROUPS.iter().flat_map(|g| cells(g.3)).map(str::to_string).collect();
        assert_eq!(all.len(), 46 + 25 + 21 + 12);
        assert_eq!(build_queue("h", &all).len(), all.len(), "every kana of the table exists in the app's data");
    }

    #[test]
    fn romaji_variants_and_prefixes() {
        assert!(accepted(&item("し"), "shi") && accepted(&item("し"), "si"));
        assert!(accepted(&item("つ"), "tu") && accepted(&item("ふ"), "hu"));
        assert!(accepted(&item("ん"), "n") && accepted(&item("ん"), "nn"));
        assert!(accepted(&item("じゃ"), "ja") && accepted(&item("じゃ"), "zya") && accepted(&item("じゃ"), "jya"));
        assert!(accepted(&item("ヲ"), "wo"));
        assert!(!accepted(&item("ぬ"), "mu"));
        assert!(possible(&item("ち"), "c") && possible(&item("ち"), "t") && !possible(&item("ち"), "k"));
    }

    #[test]
    fn keys_requeue_and_summary() {
        let a = vec!["か".to_string(), "あ".to_string()];
        let b = vec!["あ".to_string(), "か".to_string(), "か".to_string()];
        assert_eq!(sel_key("h", &a), sel_key("h", &b), "order and repeats do not matter");
        assert_ne!(sel_key("h", &a), sel_key("k", &a));
        assert_eq!(requeue_at(20, 0.0), 4);
        assert_eq!(requeue_at(20, 0.999), 11);
        assert_eq!(requeue_at(2, 0.5), 2);
        let ans = vec![
            Answer { k: "ぬ".into(), r: "nu".into(), typed: "mu".into(), ok: false, ms: 2000.0 },
            Answer { k: "か".into(), r: "ka".into(), typed: "ka".into(), ok: true, ms: 800.0 },
            Answer { k: "ぬ".into(), r: "nu".into(), typed: "nu".into(), ok: true, ms: 1500.0 },
        ];
        let p = per_kana(&ans);
        assert_eq!(p.len(), 2);
        assert_eq!((p[0].k.as_str(), p[0].misses, p[0].ms), ("ぬ", 1, 3500.0));
        assert_eq!(fmt_time(125_400.0), "2:05");
    }
}
