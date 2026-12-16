//! Arco colors, type and the small set of controls every screen shares.

use makepad_widgets::*;

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;

    // Arco's primary indigo (web client `--primary`, oklch 0.488 0.217 264) on light surfaces.
    pub ARCO_PRIMARY = #3451D1
    pub ARCO_PRIMARY_DOWN = #2A41A8
    pub ARCO_BG = #F5F6F8
    pub ARCO_SURFACE = #FFFFFF
    pub ARCO_TEXT = #101828
    pub ARCO_MUTED = #667085
    pub ARCO_BORDER = #E4E7EC
    pub ARCO_DANGER = #B42318
    pub ARCO_WARNING = #93370D
    pub ARCO_WARNING_BG = #FFF6E5
    pub ARCO_SUCCESS = #067647
    pub ARCO_SELECTED = #EEF2FF

    pub ArcoText = <Label> {
        padding: 0, margin: 0
        width: Fit, height: Fit
        draw_text: {
            color: (ARCO_TEXT)
            text_style: <THEME_FONT_REGULAR> { font_size: 11.0, line_spacing: 1.3 }
            wrap: Word
        }
    }

    pub TitleText = <ArcoText> {
        draw_text: { text_style: <THEME_FONT_BOLD> { font_size: 13.0 } }
    }

    pub StrongText = <ArcoText> {
        draw_text: { text_style: <THEME_FONT_BOLD> { font_size: 11.0 } }
    }

    pub MutedText = <ArcoText> {
        draw_text: {
            color: (ARCO_MUTED)
            text_style: <THEME_FONT_REGULAR> { font_size: 9.5 }
        }
    }

    pub ErrorText = <ArcoText> {
        draw_text: { color: (ARCO_DANGER) }
    }

    pub Card = <RoundedView> {
        width: Fill, height: Fit
        flow: Down, spacing: 8
        padding: 14
        draw_bg: {
            color: (ARCO_SURFACE)
            border_radius: 10.0
            border_size: 1.0
            border_color: (ARCO_BORDER)
        }
    }

    // Solid action button. `enabled` dims it while the action is unavailable.
    pub ArcoButton = <Button> {
        width: Fit, height: 40
        padding: {left: 16, right: 16, top: 0, bottom: 0}
        margin: 0
        align: {x: 0.5, y: 0.5}
        draw_text: {
            color: #FFFFFF
            color_hover: #FFFFFF
            color_down: #FFFFFF
            color_focus: #FFFFFF
            color_disabled: #FFFFFF
            text_style: <THEME_FONT_BOLD> { font_size: 11.0 }
        }
        draw_bg: {
            instance enabled: 1.0
            uniform base: (ARCO_PRIMARY)
            uniform pressed: (ARCO_PRIMARY_DOWN)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, 8.0);
                let color = mix(self.base, self.pressed, self.down);
                sdf.fill(mix(#98A2B3, color, self.enabled));
                return sdf.result;
            }
        }
    }

    pub DangerButton = <ArcoButton> {
        draw_bg: { base: (ARCO_DANGER), pressed: #912018 }
    }

    // Outlined secondary button.
    pub QuietButton = <Button> {
        width: Fit, height: 36
        padding: {left: 12, right: 12, top: 0, bottom: 0}
        margin: 0
        align: {x: 0.5, y: 0.5}
        draw_text: {
            color: (ARCO_TEXT)
            color_hover: (ARCO_TEXT)
            color_down: (ARCO_TEXT)
            color_focus: (ARCO_TEXT)
            color_disabled: (ARCO_MUTED)
            text_style: <THEME_FONT_REGULAR> { font_size: 10.5 }
        }
        draw_bg: {
            instance enabled: 1.0
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(1.0, 1.0, self.rect_size.x - 2.0, self.rect_size.y - 2.0, 8.0);
                sdf.fill_keep(mix(#FFFFFF, #EEF2FF, self.down));
                sdf.stroke(mix(#E4E7EC, #3451D1, self.down), 1.0);
                return sdf.result;
            }
        }
    }

    // A rounded chip for option values.
    pub ChipButton = <QuietButton> {
        height: 30
        padding: {left: 10, right: 10, top: 0, bottom: 0}
        draw_text: { text_style: <THEME_FONT_REGULAR> { font_size: 9.5 } }
    }

    pub IconButton = <Button> {
        width: 40, height: 40
        padding: 0, margin: 0
        text: ""
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 22, height: 22, margin: 0 }
        draw_icon: {
            color: (ARCO_TEXT)
            color_hover: (ARCO_TEXT)
            color_down: (ARCO_PRIMARY)
            color_focus: (ARCO_TEXT)
            color_disabled: (ARCO_MUTED)
        }
        draw_bg: {
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, min(self.rect_size.x, self.rect_size.y) * 0.5 - 1.0);
                sdf.fill(mix(#FFFFFF00, #E4E7EC, self.down));
                return sdf.result;
            }
        }
    }

    // One tappable row of a list. Emits finger actions because it has a cursor.
    pub ListRow = <View> {
        width: Fill, height: Fit
        flow: Down, spacing: 3
        padding: {left: 16, right: 16, top: 12, bottom: 12}
        cursor: Hand
        show_bg: true
        draw_bg: {
            color: (ARCO_SURFACE)
            fn pixel(self) -> vec4 {
                let line = step(self.rect_size.y - 1.0, self.pos.y * self.rect_size.y);
                return mix(self.color, #E4E7EC, line);
            }
        }
    }

    pub Field = <TextInput> {
        width: Fill, height: Fit
        padding: {left: 12, right: 12, top: 10, bottom: 10}
        is_multiline: false
        draw_text: {
            color: (ARCO_TEXT)
            color_hover: (ARCO_TEXT)
            color_focus: (ARCO_TEXT)
            color_empty: #98A2B3
            color_empty_focus: #98A2B3
            text_style: <THEME_FONT_REGULAR> { font_size: 11.0 }
        }
        draw_bg: {
            color: (ARCO_SURFACE)
            color_hover: (ARCO_SURFACE)
            color_focus: (ARCO_SURFACE)
            border_color: (ARCO_BORDER)
            border_color_hover: (ARCO_BORDER)
            border_color_focus: (ARCO_PRIMARY)
            border_radius: 8.0
            border_size: 1.0
        }
        draw_selection: { color: #C7D2FE, color_hover: #C7D2FE, color_focus: #C7D2FE }
        draw_cursor: { color: (ARCO_PRIMARY) }
    }

    pub Spacer = <View> { width: Fill, height: Fill }
}

/// Dims or restores a button drawn with `instance enabled`.
pub fn set_enabled(cx: &mut Cx, button: &ButtonRef, enabled: bool) {
    button.set_enabled(cx, enabled);
    let amount = if enabled { 1.0 } else { 0.0 };
    button.apply_over(cx, live! { draw_bg: { enabled: (amount) } });
}
