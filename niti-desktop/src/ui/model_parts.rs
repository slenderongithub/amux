//! The pieces every surface of the Models page shares (niti-app/.../features/models/parts.tsx),
//! so a model reads the same on a card, in the detail sheet, the installed list and team setup.

use gpui::prelude::FluentBuilder as _;
use gpui::*;

use super::kit;
use super::theme::{MONO, Tokens, tint, tokens};
use crate::core::types::{DownloadProgress, Fit, ModelProbe, RuntimeStatus};
use crate::state::format::{fmt_bytes, fmt_eta};

/// A label: text on a solid tint of its tone, no icon and no outline (the owner's rule).
fn chip(text: impl Into<SharedString>, _ic: Option<&str>, ink: Hsla, fill: Option<Hsla>, _border: Hsla, mono: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(20.))
        .px(px(7.))
        .rounded(px(5.))
        .bg(fill.unwrap_or(ink.opacity(0.1)))
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(ink)
        .when(mono, |d| d.font_family(MONO).text_size(px(10.5)))
        .child(text.into())
}

fn tone_chip(text: &str, ic: Option<&str>, c: Hsla) -> Div {
    chip(text.to_string(), ic, c, Some(tint(c, 14.)), tint(c, 30.), false)
}

pub fn fit_badge(id: impl Into<ElementId>, fit: &Fit, t: &Tokens) -> Stateful<Div> {
    let (label, ic, c, explain) = match fit.tier.as_str() {
        "runs-well" => ("Runs well", "check-circle", t.success, "Fits in this Mac's GPU memory with room to spare."),
        "tight" => ("Tight fit", "circle-alert", t.warning, "Loads, but leaves the rest of the Mac little memory — other apps may slow down."),
        _ => ("Won't fit", "x-circle", t.destructive, "Needs more memory than this Mac's GPU can use."),
    };
    let tip = format!("{explain} Needs about {} of {}, at a {}k context.", fmt_bytes(fit.need), fmt_bytes(fit.budget), (fit.ctx / 1024.0).round());
    tone_chip(label, Some(ic), c).id(id).tooltip(kit::tip(tip))
}

pub fn capability_badges(id: &str, tools: bool, thinking: bool, license: Option<&str>, t: &Tokens) -> Div {
    let mut row = div().flex().flex_wrap().items_center().gap(px(4.));
    row = row.child(if tools {
        chip("Tools", Some("wrench"), t.primary, Some(tint(t.primary, 8.)), tint(t.primary, 25.), false).into_any_element()
    } else {
        chip("Chat only", None, t.muted_fg, None, t.border, false)
            .id(SharedString::from(format!("{id}-chat")))
            .tooltip(kit::tip("Its chat template has no tool calls, so it can talk but can't edit files or run commands as an agent."))
            .into_any_element()
    });
    if thinking {
        row = row.child(chip("Thinking", Some("brain"), t.info, Some(tint(t.info, 8.)), tint(t.info, 25.), false));
    }
    if let Some(l) = license {
        row = row.child(chip(l.to_string(), Some("shield-check"), t.muted_fg, None, t.border, false).font_weight(FontWeight::NORMAL));
    }
    row
}

pub fn readiness_badge(id: impl Into<ElementId>, probe: Option<&ModelProbe>, checking: bool, cx: &App) -> Option<AnyElement> {
    let t = tokens(cx);
    if checking {
        return Some(div().flex().items_center().gap(px(4.)).h(px(20.)).px(px(6.)).rounded(px(6.)).border_1().border_color(t.border).text_size(px(10.5)).text_color(t.muted_fg).child(kit::spinner("probe-spin", t.muted_fg, cx)).child("Checking").into_any_element());
    }
    let p = probe?;
    let (label, ic, c, explain) = match p.verdict.as_str() {
        "ready" => ("Ready", "check-circle", t.success, "Passed niti's check: it calls tools and can split work for a team."),
        "partial" => ("Partly ready", "circle-alert", t.warning, "Builds, with help: niti steers it more closely."),
        _ => ("Chat only", "x-circle", t.muted_fg, "Never called a tool in niti's check: good for questions and reviews, never given work that changes files."),
    };
    let mut tip = explain.to_string();
    for n in &p.notes {
        tip.push_str(&format!("\n• {n}"));
    }
    let base = if p.verdict == "chat-only" { chip(label, Some(ic), c, Some(t.muted), t.border, false) } else { tone_chip(label, Some(ic), c) };
    Some(base.id(id).tooltip(kit::tip(tip)).into_any_element())
}

pub fn format_badge(id: impl Into<ElementId>, format: Option<&str>, t: &Tokens) -> AnyElement {
    if format != Some("mlx") {
        return chip("GGUF", None, t.muted_fg, None, t.border, true).into_any_element();
    }
    chip("MLX", Some("zap"), t.pink, Some(tint(t.pink, 10.)), tint(t.pink, 30.), true)
        .id(id)
        .tooltip(kit::tip("Apple's MLX format, made for Apple Silicon. Runs on niti's MLX engine, which downloads once (about 140 MB) the first time an MLX model runs."))
        .into_any_element()
}

/// "mlx" is one quantization per repo; its bits are in the repo's name ("…-4bit").
pub fn quant_label(quant: &str, repo: &str) -> String {
    if quant != "mlx" {
        return quant.to_string();
    }
    let lower = repo.to_lowercase();
    let bits = regex::Regex::new(r"(\d)\s*-?bit").ok().and_then(|re| re.captures(&lower).map(|c| c[1].to_string())).or_else(|| (lower.contains("bf16") || lower.contains("fp16")).then(|| "16".to_string()));
    match bits {
        Some(b) => format!("MLX {b}-bit"),
        None => "MLX".into(),
    }
}

/// A model's display name from its id: "unsloth/Qwen3-4B-Instruct-2507-GGUF:Q4_K_M" → "Qwen3-4B-Instruct-2507".
pub fn model_name(id: &str) -> String {
    let repo = match id.rfind(':') {
        Some(i) => &id[..i],
        None => id,
    };
    let name = repo.split_once('/').map(|(_, n)| n).unwrap_or(repo);
    let re = regex::Regex::new(r"(?i)[-_.]?GGUF$").expect("static regex");
    re.replace(name, "").to_string()
}

/// Which family a repo's model is, matched on the family in the repo's name, so re-uploads
/// (unsloth/Qwen3-8B-GGUF) count as the family's.
pub fn brand_of(repo: &str) -> Option<&'static str> {
    let r = repo.to_lowercase();
    let has = |k: &str| r.contains(k);
    Some(match () {
        // A distill is its maker's (DeepSeek-R1-Distill-Qwen is DeepSeek's), so they go first.
        _ if has("deepseek") => "deepseek",
        _ if has("qwen") || has("qwq") => "qwen",
        _ if has("llama") || has("meta-") => "meta",
        _ if has("gemma") => "gemma",
        _ if has("mistral") || has("mixtral") || has("devstral") || has("magistral") || has("codestral") => "mistral",
        _ if has("phi-") || has("phi3") || has("phi4") || has("microsoft") => "microsoft",
        _ if has("granite") || has("ibm") => "ibm",
        _ if has("nemotron") || has("nvidia") => "nvidia",
        _ if has("lfm") || has("liquid") => "liquid",
        _ if has("gpt-oss") || has("openai") => "openai",
        _ if has("glm") || has("zai-org") || has("thudm") => "zhipu",
        _ if has("kimi") || has("moonshot") => "moonshot",
        _ if has("olmo") || has("allenai") => "ai2",
        _ if has("smollm") || has("huggingface") => "huggingface",
        _ if has("minimax") => "minimax",
        _ if has("ernie") || has("baidu") => "baidu",
        _ if has("hunyuan") || has("tencent") => "tencent",
        _ if has("command-r") || has("cohere") || has("aya-") => "cohere",
        _ if has("grok") => "xai",
        _ if has("step-") || has("stepfun") => "stepfun",
        _ if has("internlm") => "internlm",
        _ if has("01-ai") || has("/yi-") => "yi",
        _ if has("google") => "google",
        _ => return None,
    })
}

/// A family's mark: two letters of the family's name and its colour from the data palette. Drawn,
/// not a logo, so it stays sharp at every size (the owner: no makers' logos).
fn family_mark(family: &str) -> (&'static str, usize) {
    match family {
        "deepseek" => ("Ds", 0),
        "qwen" => ("Qw", 1),
        "meta" => ("Ll", 0),
        "gemma" => ("Ge", 4),
        "mistral" => ("Mi", 3),
        "microsoft" => ("Ph", 5),
        "ibm" => ("Gr", 0),
        "nvidia" => ("Ne", 4),
        "liquid" => ("Lf", 5),
        "openai" => ("Gp", 7),
        "zhipu" => ("Gl", 1),
        "moonshot" => ("Ki", 2),
        "ai2" => ("Ol", 6),
        "huggingface" => ("Sm", 7),
        "minimax" => ("Mm", 2),
        "baidu" => ("Er", 0),
        "tencent" => ("Hy", 5),
        "cohere" => ("Co", 6),
        "xai" => ("Gk", 1),
        "stepfun" => ("St", 3),
        "internlm" => ("In", 0),
        "yi" => ("Yi", 4),
        _ => ("Go", 0),
    }
}

/// A model's mark: its family's letters on a solid tint, or the uploader's for families we don't
/// know.
pub fn model_mark(repo: &str, size: f32, t: &Tokens) -> Div {
    match brand_of(repo) {
        Some(b) => {
            let (letters, i) = family_mark(b);
            mark_tile(letters.to_string(), t.data(i), size)
        }
        None => monogram(repo.split('/').next().unwrap_or(repo), size, t),
    }
}

/// The uploader's monogram, tinted from the name so the same uploader always has the same colour.
pub fn monogram(name: &str, size: f32, t: &Tokens) -> Div {
    let mut h: u32 = 0;
    for c in name.chars() {
        h = h.wrapping_mul(31).wrapping_add(c as u32);
    }
    let letters: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).take(2).collect::<String>();
    let mut cs = letters.chars();
    let letters = match cs.next() {
        Some(f) => f.to_uppercase().collect::<String>() + &cs.as_str().to_lowercase(),
        None => "?".to_string(),
    };
    mark_tile(letters, t.data(h as usize % 8), size)
}

fn mark_tile(letters: String, c: Hsla, size: f32) -> Div {
    div()
        .flex_none()
        .size(px(size))
        .rounded(px((size * 0.3).max(6.)))
        .bg(tint(c, 18.))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px((size * 0.4).max(10.)))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c)
        .child(letters)
}

pub fn is_active(d: Option<&DownloadProgress>) -> bool {
    d.is_some_and(|d| matches!(d.state.as_str(), "queued" | "downloading" | "verifying"))
}

/// A download's live state: a bar with bytes, speed and time left.
pub fn download_bar(id: &str, d: &DownloadProgress, compact: bool, cx: &App) -> Div {
    let t = tokens(cx);
    let pct = if d.total > 0.0 { (d.received / d.total * 100.0).min(100.0) } else { 0.0 };
    let label = match d.state.as_str() {
        "verifying" => "Verifying checksum…".to_string(),
        "queued" => "Starting…".to_string(),
        _ => format!("{} of {}", fmt_bytes(d.received), fmt_bytes(d.total)),
    };
    div().flex().flex_col().w_full().gap(px(6.)).child(kit::bar(SharedString::from(format!("dl-{id}")), pct as f32, 6., t.primary, cx)).when(!compact, |el| {
        el.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(11.))
                .text_color(t.muted_fg)
                .child(label)
                .when(d.state == "downloading" && d.bytes_per_sec > 0.0, |r| r.child("·").child(format!("{}/s", fmt_bytes(d.bytes_per_sec))).child(div().ml_auto().child(fmt_eta(d.total - d.received, d.bytes_per_sec)))),
        )
    })
}

/// The MLX engine arriving: which step, and how much of the Python download is in.
pub fn engine_install_bar(status: &RuntimeStatus, cx: &App) -> Div {
    let t = tokens(cx);
    let pct = match status.stage.as_deref() {
        Some("python") => status.total.filter(|t| *t > 0.0).map(|tot| status.received.unwrap_or(0.0) / tot * 100.0).unwrap_or(5.0),
        Some("packages") => 100.0,
        _ => 5.0,
    };
    let text = if status.stage.as_deref() == Some("packages") {
        "Installing MLX packages (checksum-verified)…".to_string()
    } else {
        format!("Downloading the MLX engine · {}{}", fmt_bytes(status.received.unwrap_or(0.0)), status.total.map(|x| format!(" of {}", fmt_bytes(x))).unwrap_or_default())
    };
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .w_full()
        .child(kit::spinner("mlx-install", t.pink, cx))
        .child(div().flex().flex_col().flex_1().gap(px(4.)).child(kit::bar("mlx-bar", pct as f32, 6., t.pink, cx)).child(div().text_size(px(11.)).text_color(t.muted_fg).child(text)))
}

#[cfg(test)]
mod tests {
    use super::brand_of;

    #[test]
    fn marks_follow_the_family_not_the_uploader() {
        assert_eq!(brand_of("unsloth/Qwen3-8B-GGUF"), Some("qwen"));
        assert_eq!(brand_of("bartowski/Llama-3.2-3B-Instruct-GGUF"), Some("meta"));
        assert_eq!(brand_of("lmstudio-community/gemma-3-12b-it-GGUF"), Some("gemma"));
        assert_eq!(brand_of("mistralai/Devstral-Small-2507"), Some("mistral"));
        assert_eq!(brand_of("ggml-org/gpt-oss-20b-GGUF"), Some("openai"));
        assert_eq!(brand_of("bartowski/DeepSeek-R1-Distill-Qwen-14B-GGUF"), Some("deepseek"));
        assert_eq!(brand_of("ornith-ai/Ornith-1.5-9B"), None);
    }
}
