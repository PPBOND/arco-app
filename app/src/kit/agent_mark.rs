//! The mark of an agent: the logo of the product behind it, in the product's own colors. In front
//! of a row it stands on a quiet tile, beside a line of text it stands alone. An agent without a
//! logo here gets its initial on a tile in a color picked by its name.
//!
//! `resources/icons/logos.py` takes the logos from their sources.

use makepad_widgets::*;

use crate::style;

live_design! {
    link widgets;
    use link::theme::*;
    use link::shaders::*;
    use link::arco_palette::*;
    use crate::style::*;

    AgentMarkBase = {{AgentMark}} {
        align: {x: 0.5, y: 0.5}
        draw_tile: {
            instance color: #0000
            // The continuous corners of `SmoothView`, in proportion to the tile.
            fn pixel(self) -> vec4 {
                let p = self.pos * self.rect_size;
                let c = self.rect_size * 0.5;
                let r = min(c.x, c.y) * 0.7;
                let q = abs(p - c) - c + vec2(r, r);
                let x = max(q.x, 0.0);
                let y = max(q.y, 0.0);
                let edge = pow(pow(x, 2.5) + pow(y, 2.5), 0.4) + min(max(q.x, q.y), 0.0) - r;
                let a = clamp(0.5 - edge / max(length(dFdy(p)), 0.001), 0.0, 1.0) * self.color.w;
                return vec4(self.color.xyz * a, a);
            }
        }
        draw_logo: {
            // One of `Paint`.
            instance paint: 0.0
            // An icon holds only its shape. These are the colors of the logos with several, on the
            // square of 24 units they are drawn on.
            fn get_color(self) -> vec4 {
                let p = self.pos * 24.0;
                if self.paint < 0.5 {
                    return self.color;
                }
                if self.paint < 1.5 {
                    let green = clamp(1.0 - dot(p - vec2(7.0, 15.5), vec2(4.0, -3.5)) / 28.25, 0.0, 1.0);
                    let red = clamp(1.0 - dot(p - vec2(8.0, 5.5), vec2(3.5, 5.5)) / 42.5, 0.0, 1.0);
                    let yellow = clamp(1.0 - dot(p - vec2(3.5, 13.5), vec2(14.0, -1.5)) / 91.2, 0.0, 1.0);
                    return mix(mix(mix(#x3186FF, #x08B962, green), #xF94543, red), #xFABC12, yellow);
                }
                if self.paint < 2.5 {
                    let across = clamp((p.x - 7.0) / 10.0, 0.0, 1.0) * 2.0;
                    let top = mix(#xC4BB3F, #xF35A42, clamp((p.x - 9.0) / 6.0, 0.0, 1.0));
                    let left = mix(#x66B886, #x6E9AB0, clamp(across, 0.0, 1.0));
                    let side = mix(left, #xC96C7E, clamp(across - 1.0, 0.0, 1.0));
                    let upper = mix(top, side, clamp((p.y - 3.0) / 5.0, 0.0, 1.0));
                    return mix(upper, #x3D8FFA, smoothstep(7.0, 13.5, p.y));
                }
                if self.paint < 3.5 {
                    let band = (p.y - 4.14) / 3.143;
                    if band < 1.0 { return #xFFD700; }
                    if band < 2.0 { return #xFFAF00; }
                    if band < 3.0 { return #xFF8205; }
                    if band < 4.0 { return #xFA500F; }
                    return #xE10500;
                }
                if self.paint < 4.5 {
                    if p.x > 16.9 { return #x21C19A; }
                    if p.x > 9.05 && p.y > 7.4 && p.y < 16.7 { return #x21C19A; }
                    if p.y < 12.0 { return #x3969CA; }
                    return #x0294DE;
                }
                if p.x > 17.8 && p.y < 6.6 { return #x1783FF; }
                return self.color;
            }
        }
        draw_letter: { color: #FFFFFF, text_style: <ArcoStrong> {} }
    }

    // In front of a row, on a tile.
    pub AgentMark = <AgentMarkBase> {
        width: 38, height: 38
        plate: (ARCO_FILL)
        share: 0.66
    }

    // Beside a line of text, by itself.
    pub AgentLogo = <AgentMarkBase> {
        width: 20, height: 20
        plate: #0000
        share: 1.0
    }
}

/// How the shader colors a logo: in the ink it is given, or in the colors of one product.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Paint {
    Ink,
    Gemini,
    Antigravity,
    Mistral,
    Devin,
    Kimi,
}

#[derive(Debug)]
struct Logo {
    /// The id Arco knows the agent by, and the name of its file.
    agent: &'static str,
    /// The file among the symbols of `SymbolSet`.
    symbol: LiveId,
    /// The ink on a light and on a dark page.
    light: u32,
    dark: u32,
    paint: Paint,
}

const fn logo(agent: &'static str, symbol: LiveId, light: u32, dark: u32, paint: Paint) -> Logo {
    Logo {
        agent,
        symbol,
        light,
        dark,
        paint,
    }
}

const BLACK: u32 = 0x000000;
const WHITE: u32 = 0xFFFFFF;

/// The agents Arco can run. The product decides, not the model: Codex has the logo of OpenAI.
static LOGOS: [Logo; 22] = [
    logo("amp", live_id!(logo_amp), 0xF34E3F, 0xF34E3F, Paint::Ink),
    logo(
        "antigravity",
        live_id!(logo_antigravity),
        BLACK,
        WHITE,
        Paint::Antigravity,
    ),
    logo("auggie", live_id!(logo_auggie), BLACK, WHITE, Paint::Ink),
    logo(
        "claude",
        live_id!(logo_claude),
        0xD97757,
        0xD97757,
        Paint::Ink,
    ),
    logo("cline", live_id!(logo_cline), BLACK, WHITE, Paint::Ink),
    logo(
        "codebuddy",
        live_id!(logo_codebuddy),
        0x6C4DFF,
        0x8B73FF,
        Paint::Ink,
    ),
    logo("codex", live_id!(logo_codex), BLACK, WHITE, Paint::Ink),
    logo("copilot", live_id!(logo_copilot), BLACK, WHITE, Paint::Ink),
    logo("cursor", live_id!(logo_cursor), BLACK, WHITE, Paint::Ink),
    logo(
        "deepseek",
        live_id!(logo_deepseek),
        0x4D6BFE,
        0x4D6BFE,
        Paint::Ink,
    ),
    logo("devin", live_id!(logo_devin), BLACK, WHITE, Paint::Devin),
    logo("droid", live_id!(logo_droid), BLACK, WHITE, Paint::Ink),
    logo("gemini", live_id!(logo_gemini), BLACK, WHITE, Paint::Gemini),
    logo("goose", live_id!(logo_goose), BLACK, WHITE, Paint::Ink),
    logo("grok", live_id!(logo_grok), BLACK, WHITE, Paint::Ink),
    logo("kilo", live_id!(logo_kilo), BLACK, WHITE, Paint::Ink),
    logo("kimi", live_id!(logo_kimi), BLACK, WHITE, Paint::Kimi),
    logo("kiro", live_id!(logo_kiro), 0x9046FF, 0xA370FF, Paint::Ink),
    logo(
        "opencode",
        live_id!(logo_opencode),
        BLACK,
        WHITE,
        Paint::Ink,
    ),
    logo("pi", live_id!(logo_pi), BLACK, WHITE, Paint::Ink),
    logo(
        "qwen-code",
        live_id!(logo_qwen_code),
        0x082DFF,
        0x5C75FF,
        Paint::Ink,
    ),
    logo("vibe", live_id!(logo_vibe), BLACK, WHITE, Paint::Mistral),
];

fn logo_of(agent_id: &str) -> Option<&'static Logo> {
    let known = |id: &str| LOGOS.iter().find(|logo| logo.agent == id);
    // Another account of an agent runs on the same program.
    known(agent_id).or_else(|| known(arco_mobile_core::proto::harness_of(agent_id)))
}

/// The color that stands for an agent in a chart, the same on a light and on a dark page. Several
/// products have a black logo, so these have a color of their own. Another account of an agent is
/// a lighter shade of it.
pub fn chart_color(agent_id: &str) -> Vec4 {
    const COLORS: [(&str, u32); 6] = [
        ("claude", 0xD97757),
        ("codex", 0x10A37F),
        ("pi", 0x7A5AF8),
        ("antigravity", 0x3D8FFA),
        ("gemini", 0x3186FF),
        ("cursor", 0x8E8E93),
    ];
    let harness = arco_mobile_core::proto::harness_of(agent_id);
    let color = COLORS
        .iter()
        .find(|(agent, _)| *agent == harness)
        .map_or_else(|| initial(harness).1, |(_, color)| *color);
    let color = style::fixed_color(color, 1.0);
    if harness == agent_id {
        return color;
    }
    let lighter = |channel: f32| channel + (1.0 - channel) * 0.42;
    vec4(lighter(color.x), lighter(color.y), lighter(color.z), 1.0)
}

/// The initial of an agent without a logo, and the color of its tile.
fn initial(agent_id: &str) -> (String, u32) {
    const CALM: [u32; 6] = [0x5856D6, 0x34A853, 0xAF52DE, 0xFF9500, 0x30B0C7, 0xFF2D55];
    let letter = agent_id
        .chars()
        .next()
        .unwrap_or('A')
        .to_uppercase()
        .to_string();
    let sum: usize = agent_id.to_ascii_lowercase().bytes().map(usize::from).sum();
    (letter, CALM[sum % CALM.len()])
}

#[derive(Live, Widget)]
pub struct AgentMark {
    #[redraw]
    #[live]
    draw_tile: DrawQuad,
    #[live]
    draw_logo: DrawIcon,
    #[live]
    draw_letter: DrawText,
    #[walk]
    walk: Walk,
    #[layout]
    layout: Layout,
    /// The tile behind a logo.
    #[live]
    plate: Vec4,
    /// How much of its box a logo takes.
    #[live(1.0)]
    share: f64,
    /// The page is dark in both palettes, like the night sky.
    #[live(false)]
    night: bool,
    #[rust]
    agent: String,
    /// The initial of an agent without a logo; empty for the others.
    #[rust]
    letter: String,
}

impl LiveHook for AgentMark {
    fn after_apply(&mut self, cx: &mut Cx, apply: &mut Apply, _: usize, _: &[LiveNode]) {
        // Applying the templates again, for the other palette, writes their values over the agent's.
        if matches!(apply.from, ApplyFrom::UpdateFromDoc { .. }) && !self.agent.is_empty() {
            self.dress(cx);
        }
    }
}

impl AgentMark {
    /// Shows the mark of `agent_id`. Rows are filled on every draw, so the same one costs nothing.
    pub fn set(&mut self, cx: &mut Cx, agent_id: &str) {
        if self.agent != agent_id {
            agent_id.clone_into(&mut self.agent);
            self.dress(cx);
        }
    }

    fn dress(&mut self, cx: &mut Cx) {
        self.letter.clear();
        let tile = if let Some(logo) = logo_of(&self.agent) {
            let dark = self.night || style::is_dark();
            let ink = style::fixed_color(if dark { logo.dark } else { logo.light }, 1.0);
            let (file, paint) = (style::symbol(logo.symbol), f64::from(logo.paint as u8));
            self.draw_logo
                .apply_over(cx, live! { svg_file: (file), color: (ink), paint: (paint) });
            self.plate
        } else {
            let (letter, color) = initial(&self.agent);
            self.letter = letter;
            style::fixed_color(color, 1.0)
        };
        self.draw_tile.apply_over(cx, live! { color: (tile) });
        self.draw_tile.redraw(cx);
    }
}

impl Widget for AgentMark {
    fn handle_event(&mut self, _: &mut Cx, _: &Event, _: &mut Scope) {}

    fn draw_walk(&mut self, cx: &mut Cx2d, _: &mut Scope, walk: Walk) -> DrawStep {
        let size = cx.peek_walk_turtle(walk).size;
        let side = size.x.min(size.y);
        self.draw_tile.begin(cx, walk, self.layout);
        if self.letter.is_empty() {
            let side = side * self.share;
            self.draw_logo.draw_walk(cx, Walk::fixed(side, side));
        } else {
            // Points are 4/3 of a layout unit: the letter takes a little less than half the tile.
            self.draw_letter.text_style.font_size = (side * 0.35) as f32;
            self.draw_letter
                .draw_walk(cx, Walk::fit(), Align::default(), &self.letter);
        }
        self.draw_tile.end(cx);
        DrawStep::done()
    }
}

impl AgentMarkRef {
    pub fn set(&self, cx: &mut Cx, agent_id: &str) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.set(cx, agent_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agent_of_arco_has_its_logo_in_the_package() {
        // The ids in the registry of arco-core, and the three it runs without it.
        for agent in [
            "claude",
            "codex",
            "pi",
            "antigravity",
            "devin",
            "kiro",
            "gemini",
            "opencode",
            "cursor",
            "copilot",
            "goose",
            "cline",
            "kimi",
            "qwen-code",
            "droid",
            "amp",
            "auggie",
            "vibe",
            "kilo",
            "grok",
            "deepseek",
            "codebuddy",
        ] {
            assert_eq!(logo_of(agent).map(|logo| logo.agent), Some(agent));
        }
        let icons = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/icons");
        for logo in &LOGOS {
            let file = format!("logo-{}.svg", logo.agent);
            assert!(icons.join(&file).is_file(), "{file}");
            let name = logo.agent.replace('-', "_");
            assert_eq!(logo.symbol, LiveId::from_str(&format!("logo_{name}")));
            let listed = format!("logo_{name}: dep(\"crate://self/resources/icons/{file}\")");
            assert!(include_str!("../style.rs").contains(&listed), "{listed}");
        }
    }

    #[test]
    fn another_account_has_the_logo_of_its_agent() {
        let agent = |id: &str| logo_of(id).map(|logo| logo.agent);
        assert_eq!(agent("codex-0123456789abcdef"), Some("codex"));
        assert_eq!(agent("claude-00ff00ff00ff00ff"), Some("claude"));
        // Another product with a similar name gets its initial instead of a wrong logo.
        assert_eq!(agent("codex-mini"), None);
        assert_eq!(agent("fake"), None);
        assert_eq!(initial("fake").0, "F");
        assert_eq!(initial("").0, "A");
    }

    #[test]
    fn a_logo_in_one_ink_shows_on_both_pages() {
        for logo in LOGOS.iter().filter(|logo| logo.light == BLACK) {
            assert_eq!(logo.dark, WHITE, "{}", logo.agent);
        }
        let claude = logo_of("claude").unwrap();
        assert_eq!(
            (claude.light, claude.dark, claude.paint),
            (0xD97757, 0xD97757, Paint::Ink)
        );
    }
}
