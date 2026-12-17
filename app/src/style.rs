//! Arco colors, type and the controls every screen shares, in the light style of Kettu's phone
//! app: a white page, neutral greys, blue to allow and orange for the main action of a screen.
//! Sizes follow Kettu's dp one to one; Kettu's text sizes in sp become points times 0.75, since
//! Makepad draws a point as 4/3 of a layout unit.

use makepad_widgets::*;

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;

    pub ARCO_BG = #FFFFFF
    pub ARCO_SURFACE = #FFFFFF
    pub ARCO_SURFACE_MUTED = #F0F0F1
    pub ARCO_TEXT = #x1F1F1F
    pub ARCO_MUTED = #x6E6E6E
    pub ARCO_FAINT = #x9A9A9A
    pub ARCO_BORDER = #E6E6E6
    pub ARCO_PRIMARY = #x0060E2
    pub ARCO_PRIMARY_DOWN = #x0A59CC
    pub ARCO_PRIMARY_SOFT = #E8F0FC
    pub ARCO_ACCENT = #F2581B
    pub ARCO_ACCENT_DOWN = #C2410C
    pub ARCO_ACCENT_SOFT = #FFF4EE
    pub ARCO_DANGER = #DC3F3A
    pub ARCO_DANGER_SOFT = #FAF3F2
    pub ARCO_WARNING = #x936600
    pub ARCO_WARNING_BG = #F9F4E6
    pub ARCO_SUCCESS = #x22A06B
    pub ARCO_SELECTED = #E8F0FC
    // Secondary ink for text that matters less than the body but more than captions.
    pub ARCO_TEXT2 = #x5C5C5C
    // Fills of user bubbles, chips and segmented tracks.
    pub ARCO_SUBTLE = #F4F4F5
    // A hairline between rows.
    pub ARCO_LINE = #EFEFEF
    // The filled stop button.
    pub ARCO_INK = #x1B1C1F
    // "Waiting": the conversation needs the user.
    pub ARCO_ATT = #C2410C
    pub ARCO_ATT_DOT = #FA5615
    // The composer's tray around its white card.
    pub ARCO_TRAY = #F4F4F4

    // Monospace for code and tool output. Makepad's code font has Latin glyphs only, so Chinese
    // in a command's output fell back to empty boxes; this one keeps the theme's Chinese and
    // emoji fonts behind the monospace Latin.
    pub ARCO_FONT_CODE = <THEME_FONT_REGULAR> {
        font_size: 9.0
        font_family: {
            latin = font("crate://makepad_widgets/resources/LiberationMono-Regular.ttf", 0.0, 0.0)
        }
        line_spacing: 1.35
    }

    // Kettu's body: 16sp.
    pub ArcoText = <Label> {
        padding: 0, margin: 0
        width: Fit, height: Fit
        draw_text: {
            color: (ARCO_TEXT)
            text_style: <THEME_FONT_REGULAR> { font_size: 12.0, line_spacing: 1.4 }
        }
    }

    // Kettu's greeting: 26sp semibold.
    pub LargeTitle = <ArcoText> {
        draw_text: { text_style: <THEME_FONT_BOLD> { font_size: 19.5, line_spacing: 1.2 } }
    }

    // Kettu's navigation title: 17sp semibold.
    pub TitleText = <ArcoText> {
        draw_text: { text_style: <THEME_FONT_BOLD> { font_size: 12.75 } }
    }

    // Kettu's row title: 16sp.
    pub StrongText = <ArcoText> {
        draw_text: { text_style: <THEME_FONT_BOLD> { font_size: 12.0 } }
    }

    // Kettu's facts: 13sp.
    pub MutedText = <ArcoText> {
        draw_text: {
            color: (ARCO_MUTED)
            text_style: <THEME_FONT_REGULAR> { font_size: 9.75 }
        }
    }

    // Kettu's tags: 11sp.
    pub SmallText = <ArcoText> {
        draw_text: {
            color: (ARCO_FAINT)
            text_style: <THEME_FONT_REGULAR> { font_size: 8.5 }
        }
    }

    // Kettu's glass circle buttons of the top bar: 42 across, white with a hairline rim.
    pub GlassButton = <Button> {
        width: 42, height: 42
        padding: 0, margin: 0
        text: ""
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 18, height: 18, margin: 0 }
        draw_icon: {
            color: (ARCO_TEXT)
            color_hover: (ARCO_TEXT)
            color_down: (ARCO_TEXT)
            color_focus: (ARCO_TEXT)
            color_disabled: (ARCO_FAINT)
        }
        draw_bg: {
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                let center = self.rect_size * 0.5;
                let radius = min(self.rect_size.x, self.rect_size.y) * 0.5 - 1.0;
                sdf.circle(center.x, center.y + 0.6, radius);
                sdf.fill(#00000010);
                sdf.circle(center.x, center.y, radius - 0.4);
                sdf.fill_keep(mix(#FFFFFF, #F2F2F3, self.down));
                sdf.stroke(#00000014, 0.8);
                return sdf.result;
            }
        }
    }

    pub ErrorText = <ArcoText> {
        draw_text: { color: (ARCO_DANGER) }
    }

    // "Needs you 2": the muted heading above a group of cards.
    pub SectionTitle = <View> {
        width: Fill, height: Fit
        padding: {left: 22, right: 22, top: 14, bottom: 6}
        spacing: 6
        align: {y: 0.5}
        text = <ArcoText> {
            draw_text: {
                color: (ARCO_MUTED)
                text_style: <THEME_FONT_BOLD> { font_size: 9.5 }
            }
        }
        count = <ArcoText> {
            draw_text: {
                color: (ARCO_FAINT)
                text_style: <THEME_FONT_REGULAR> { font_size: 9.5 }
            }
        }
    }

    pub Card = <RoundedView> {
        width: Fill, height: Fit
        flow: Down, spacing: 10
        padding: 16
        draw_bg: {
            color: (ARCO_SURFACE)
            border_radius: 8.0
            border_size: 1.0
            border_color: (ARCO_BORDER)
        }
    }

    // A small filled circle that shows a state next to text.
    pub Dot = <View> {
        width: 8, height: 8
        show_bg: true
        draw_bg: {
            color: (ARCO_FAINT)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, self.rect_size.x * 0.5);
                sdf.fill(self.color);
                return sdf.result;
            }
        }
    }

    // A soft circle holding an icon at the start of a card.
    pub IconBadge = <View> {
        width: 40, height: 40
        align: {x: 0.5, y: 0.5}
        show_bg: true
        draw_bg: {
            color: (ARCO_PRIMARY_SOFT)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                let radius = min(self.rect_size.x, self.rect_size.y) * 0.5;
                sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, radius);
                sdf.fill(self.color);
                return sdf.result;
            }
        }
        icon = <Icon> {
            icon_walk: { width: 20, height: 20 }
            draw_icon: { color: (ARCO_PRIMARY) }
        }
    }

    // The main action of a screen: orange, full height, rounded.
    pub ArcoButton = <Button> {
        width: Fit, height: 48
        padding: {left: 20, right: 20, top: 0, bottom: 0}
        margin: 0
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 18, height: 18, margin: {right: 6} }
        draw_icon: {
            color: #FFFFFF
            color_hover: #FFFFFF
            color_down: #FFFFFF
            color_focus: #FFFFFF
            color_disabled: #FFFFFF
        }
        draw_text: {
            color: #FFFFFF
            color_hover: #FFFFFF
            color_down: #FFFFFF
            color_focus: #FFFFFF
            color_disabled: #FFFFFF
            text_style: <THEME_FONT_BOLD> { font_size: 11.5 }
        }
        draw_bg: {
            instance enabled: 1.0
            uniform base: (ARCO_ACCENT)
            uniform pressed: (ARCO_ACCENT_DOWN)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, 7.0);
                let color = mix(self.base, self.pressed, self.down);
                sdf.fill(mix(#C9C9CC, color, self.enabled));
                return sdf.result;
            }
        }
    }

    // Allowing: a soft blue button with blue text.
    pub SoftButton = <ArcoButton> {
        draw_icon: {
            color: (ARCO_PRIMARY)
            color_hover: (ARCO_PRIMARY)
            color_down: (ARCO_PRIMARY)
            color_focus: (ARCO_PRIMARY)
            color_disabled: (ARCO_FAINT)
        }
        draw_text: {
            color: (ARCO_PRIMARY)
            color_hover: (ARCO_PRIMARY)
            color_down: (ARCO_PRIMARY)
            color_focus: (ARCO_PRIMARY)
            color_disabled: (ARCO_FAINT)
        }
        draw_bg: {
            base: (ARCO_PRIMARY_SOFT)
            pressed: #D6E5FA
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, 7.0);
                let color = mix(self.base, self.pressed, self.down);
                sdf.fill(mix(#F0F0F1, color, self.enabled));
                return sdf.result;
            }
        }
    }

    pub DangerButton = <ArcoButton> {
        draw_bg: { base: (ARCO_DANGER), pressed: #B9322E }
    }

    // A secondary action: white with a soft border.
    pub QuietButton = <Button> {
        width: Fit, height: 40
        padding: {left: 14, right: 14, top: 0, bottom: 0}
        margin: 0
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 16, height: 16, margin: {right: 6} }
        draw_icon: {
            color: (ARCO_TEXT)
            color_hover: (ARCO_TEXT)
            color_down: (ARCO_TEXT)
            color_focus: (ARCO_TEXT)
            color_disabled: (ARCO_FAINT)
        }
        draw_text: {
            color: (ARCO_TEXT)
            color_hover: (ARCO_TEXT)
            color_down: (ARCO_TEXT)
            color_focus: (ARCO_TEXT)
            color_disabled: (ARCO_FAINT)
            text_style: <THEME_FONT_REGULAR> { font_size: 10.5 }
        }
        draw_bg: {
            instance enabled: 1.0
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(1.0, 1.0, self.rect_size.x - 2.0, self.rect_size.y - 2.0, 6.0);
                sdf.fill_keep(mix(#FFFFFF, #F0F0F1, self.down));
                sdf.stroke(#E2E2E4, 1.0);
                return sdf.result;
            }
        }
    }

    // A rounded chip for option values and small inline choices.
    pub ChipButton = <Button> {
        width: Fit, height: 32
        padding: {left: 12, right: 12, top: 0, bottom: 0}
        margin: 0
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 14, height: 14, margin: {right: 4} }
        draw_icon: {
            color: (ARCO_MUTED)
            color_hover: (ARCO_MUTED)
            color_down: (ARCO_MUTED)
            color_focus: (ARCO_MUTED)
            color_disabled: (ARCO_FAINT)
        }
        draw_text: {
            color: (ARCO_TEXT)
            color_hover: (ARCO_TEXT)
            color_down: (ARCO_TEXT)
            color_focus: (ARCO_TEXT)
            color_disabled: (ARCO_FAINT)
            text_style: <THEME_FONT_REGULAR> { font_size: 9.5 }
        }
        draw_bg: {
            instance enabled: 1.0
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.rect_size.y * 0.25);
                sdf.fill(mix(#F4F4F5, #E2E2E4, self.down));
                return sdf.result;
            }
        }
    }

    // A round icon button, like the back and menu buttons of the header.
    pub IconButton = <Button> {
        width: 40, height: 40
        padding: 0, margin: 0
        text: ""
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 20, height: 20, margin: 0 }
        draw_icon: {
            color: (ARCO_TEXT)
            color_hover: (ARCO_TEXT)
            color_down: (ARCO_PRIMARY)
            color_focus: (ARCO_TEXT)
            color_disabled: (ARCO_FAINT)
        }
        draw_bg: {
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                let radius = min(self.rect_size.x, self.rect_size.y) * 0.5 - 1.0;
                sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, radius);
                sdf.fill_keep(mix(#FFFFFF, #F0F0F1, self.down));
                sdf.stroke(#E6E6E6, 1.0);
                return sdf.result;
            }
        }
    }

    // An icon without a circle, for actions inside a card.
    pub PlainIconButton = <IconButton> {
        width: 36, height: 36
        icon_walk: { width: 18, height: 18 }
        draw_icon: { color: (ARCO_FAINT), color_hover: (ARCO_MUTED), color_focus: (ARCO_FAINT) }
        draw_bg: {
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, min(self.rect_size.x, self.rect_size.y) * 0.5 - 1.0);
                sdf.fill(mix(#FFFFFF00, #F0F0F1, self.down));
                return sdf.result;
            }
        }
    }

    // One tappable card of a list. Emits finger actions because it has a cursor.
    pub ListRow = <View> {
        width: Fill, height: Fit
        flow: Down, spacing: 3
        margin: {left: 14, right: 14, top: 4, bottom: 4}
        padding: {left: 16, right: 14, top: 13, bottom: 13}
        cursor: Hand
        show_bg: true
        draw_bg: {
            color: (ARCO_SURFACE)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.5, 0.5, self.rect_size.x - 1.0, self.rect_size.y - 1.0, 7.0);
                sdf.fill_keep(self.color);
                sdf.stroke(#EFEFEF, 1.0);
                return sdf.result;
            }
        }
    }

    pub Field = <TextInput> {
        width: Fill, height: Fit
        padding: {left: 14, right: 14, top: 12, bottom: 12}
        is_multiline: false
        draw_text: {
            color: (ARCO_TEXT)
            color_hover: (ARCO_TEXT)
            color_focus: (ARCO_TEXT)
            color_empty: (ARCO_FAINT)
            color_empty_focus: (ARCO_FAINT)
            text_style: <THEME_FONT_REGULAR> { font_size: 11.0 }
        }
        // Every state is set: an empty field otherwise falls back to the theme's grey inset.
        draw_bg: {
            color: (ARCO_SURFACE)
            color_hover: (ARCO_SURFACE)
            color_focus: (ARCO_SURFACE)
            color_down: (ARCO_SURFACE)
            color_empty: (ARCO_SURFACE)
            color_disabled: (ARCO_SURFACE_MUTED)
            border_color: (ARCO_BORDER)
            border_color_hover: (ARCO_BORDER)
            border_color_focus: (ARCO_PRIMARY)
            border_color_down: (ARCO_PRIMARY)
            border_color_empty: (ARCO_BORDER)
            border_color_disabled: (ARCO_BORDER)
            border_color_2: vec4(-1.0, -1.0, -1.0, -1.0)
            border_radius: 6.0
            border_size: 1.0
        }
        draw_selection: { color: #CCE0FA, color_hover: #CCE0FA, color_focus: #CCE0FA }
        draw_cursor: { color: (ARCO_PRIMARY) }
    }

    pub Spacer = <View> { width: Fill, height: Fill }

    // An image with rounded corners. Set `width` and `height` from its pixel size; the texture
    // stretches to them.
    pub RoundImage = <Image> {
        width: 64, height: 64
        fit: Stretch
        draw_bg: {
            uniform radius: 5.0
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.radius);
                let color = self.get_color();
                sdf.fill(vec4(color.xyz, color.w * self.opacity));
                return sdf.result;
            }
        }
    }

    // A small rounded tag, like "Running" or "Read-only".
    pub Tag = <RoundedView> {
        width: Fit, height: Fit
        padding: {left: 7, right: 7, top: 2, bottom: 2}
        draw_bg: { color: (ARCO_SUBTLE), border_radius: 4.5 }
        text = <ArcoText> {
            draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: 8.5 } }
        }
    }

    // A text button inside rows: no frame until pressed.
    pub MiniButton = <Button> {
        width: Fit, height: 30
        padding: {left: 10, right: 10, top: 0, bottom: 0}
        margin: 0
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 13, height: 13, margin: {right: 4} }
        draw_icon: {
            color: (ARCO_TEXT2)
            color_hover: (ARCO_TEXT2)
            color_down: (ARCO_TEXT2)
            color_focus: (ARCO_TEXT2)
            color_disabled: (ARCO_FAINT)
        }
        draw_text: {
            color: (ARCO_TEXT2)
            color_hover: (ARCO_TEXT2)
            color_down: (ARCO_TEXT2)
            color_focus: (ARCO_TEXT2)
            color_disabled: (ARCO_FAINT)
            text_style: <THEME_FONT_REGULAR> { font_size: 9.5 }
        }
        draw_bg: {
            instance enabled: 1.0
            uniform base: #00000000
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.rect_size.y * 0.25);
                sdf.fill(mix(self.base, #E2E2E4, self.down));
                return sdf.result;
            }
        }
    }
}

/// Dims or restores a button drawn with `instance enabled`.
pub fn set_enabled(cx: &mut Cx, button: &ButtonRef, enabled: bool) {
    button.set_enabled(cx, enabled);
    let amount = if enabled { 1.0 } else { 0.0 };
    button.apply_over(cx, live! { draw_bg: { enabled: (amount) } });
}

/// Sets a label's text only when it changed, so drawing never asks for another frame.
pub fn set_label(cx: &mut Cx, label: &LabelRef, text: &str) {
    if label.text() != text {
        label.set_text(cx, text);
    }
}

/// Sets a button's text only when it changed.
pub fn set_button(cx: &mut Cx, button: &ButtonRef, text: &str) {
    if button.text() != text {
        button.set_text(cx, text);
    }
}

/// Sets a text input's placeholder only when it changed.
pub fn set_placeholder(cx: &mut Cx, input: &TextInputRef, text: &str) {
    if let Some(mut inner) = input.borrow_mut()
        && inner.empty_text() != text
    {
        inner.set_empty_text(cx, text.to_owned());
    }
}
