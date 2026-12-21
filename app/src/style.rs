//! Shared controls and type. The active palette supplies the same roles on every screen.
//! Sizes follow Kettu's dp one to one; Kettu's text sizes in sp become points times 0.75, since
//! Makepad draws a point as 4/3 of a layout unit.

use makepad_widgets::*;

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;

    // Kettu's type sizes, sp times 0.75 (see the top of this file).
    // 16sp: the composer's text and the titles of settings rows.
    pub ARCO_SIZE_BODY = 12.0
    // 15sp: the rows of menus.
    pub ARCO_SIZE_ROW = 11.25
    // 14sp: the model capsule and the values of settings rows.
    pub ARCO_SIZE_PILL = 10.0
    // 13.5sp: group headers, the access mode and segmented controls.
    pub ARCO_SIZE_SECTION = 10.1
    // 13sp: subtitles, footnotes and the queue.
    pub ARCO_SIZE_FACTS = 9.75
    // 12.5sp: the tray footer and the captions of menus.
    pub ARCO_SIZE_META = 9.0
    // 11sp: list headers, counts and badges.
    pub ARCO_SIZE_TAG = 8.25

    // Kettu's corner radii. Makepad draws twice the given radius (see AGENTS.md), so each is
    // half of Kettu's dp.
    // 30dp: the composer tray.
    pub ARCO_RADIUS_TRAY = 10.5
    // 25dp: the composer's white card.
    pub ARCO_RADIUS_FIELD = 9.0
    // 20dp: floating menus.
    pub ARCO_RADIUS_MENU = 12.0
    // 15dp: the group cards of settings.
    pub ARCO_RADIUS_GROUP = 9.0
    // 12dp: rows of menus, attachment cards and the queue card.
    pub ARCO_RADIUS_ROW = 6.0
    // 10dp: the bare controls of the composer and file chips.
    pub ARCO_RADIUS_CONTROL = 5.0

    // Start with the same sans face for Latin and Han in conversation text.
    // Reuse Makepad's existing font paths so desktop and phone share the subset.
    pub ConversationBody = {
        font_family: {
            prose = font(
                "crate://makepad_fonts_chinese_regular/resources/LXGWWenKaiRegular.ttf",
                "crate://makepad_fonts_chinese_regular_2/resources/LXGWWenKaiRegular.ttf.2",
                0.0, 0.0
            )
            latin = font("crate://makepad_widgets/resources/IBMPlexSans-Text.ttf", -0.1, 0.0)
            emoji = font("crate://makepad_fonts_emoji/resources/NotoColorEmoji.ttf", 0.0, 0.0)
        }
        font_size: 12.0
        line_spacing: 1.43
    }

    pub ConversationStrong = <ConversationBody> {
        font_family: {
            prose = font(
                "crate://makepad_fonts_chinese_bold/resources/LXGWWenKaiBold.ttf",
                "crate://makepad_fonts_chinese_bold_2/resources/LXGWWenKaiBold.ttf.2",
                0.0, 0.0
            )
            latin = font("crate://makepad_widgets/resources/IBMPlexSans-SemiBold.ttf", -0.1, 0.0)
        }
    }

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
            text_style: <ConversationBody> { font_size: 12.0, line_spacing: 1.4 }
        }
    }

    // Kettu's greeting: 26sp semibold.
    pub LargeTitle = <ArcoText> {
        draw_text: { text_style: <ConversationStrong> { font_size: 22.0, line_spacing: 1.16 } }
    }

    // Kettu's navigation title: 17sp semibold.
    pub TitleText = <ArcoText> {
        draw_text: { text_style: <ConversationStrong> { font_size: 12.75, line_spacing: 1.22 } }
    }

    // Kettu's row title: 16sp.
    pub StrongText = <ArcoText> {
        draw_text: { text_style: <ConversationStrong> { font_size: 12.0, line_spacing: 1.24 } }
    }

    // Kettu's facts: 13sp.
    pub MutedText = <ArcoText> {
        draw_text: {
            color: (ARCO_MUTED)
            text_style: <ConversationBody> { font_size: 9.75, line_spacing: 1.3 }
        }
    }

    // Kettu's tags: 11sp.
    pub SmallText = <ArcoText> {
        draw_text: {
            color: (ARCO_FAINT)
            text_style: <ConversationBody> { font_size: 8.5, line_spacing: 1.25 }
        }
    }

    // Consistent title alignment below the host controls.
    pub PageTitleRow = <View> {
        width: Fill, height: 52
        padding: {left: 18, right: 18}
        align: {y: 0.5}, spacing: 8
    }

    // Kettu's glass circle buttons of the top bar: 42 across, white with a hairline rim.
    // Without spacing the empty label takes no room, so the icon sits in the middle. Makepad
    // scales an icon to the bounds of its paths and puts them in the top left corner of its
    // walk, so one side of the walk is Fit: the walk is then the icon itself.
    pub GlassButton = <Button> {
        width: 42, height: 42
        padding: 0, margin: 0
        spacing: 0
        text: ""
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: Fit, height: 17, margin: 0 }
        draw_icon: {
            color: (ARCO_PRIMARY)
            color_hover: (ARCO_PRIMARY)
            color_down: (ARCO_TEXT)
            color_focus: (ARCO_PRIMARY)
            color_disabled: (ARCO_FAINT)
        }
        draw_bg: {
            uniform theme_hover: (ARCO_HOVER)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, 18.0);
                sdf.fill(mix(#00000000, self.theme_hover, self.down));
                return sdf.result;
            }
        }
    }

    pub ToolbarButton = <GlassButton> {
        width: 44, height: 44
        icon_walk: {width: 17, height: Fit}
        draw_icon: {
            color: (ARCO_TEXT2)
            color_hover: (ARCO_TEXT)
            color_focus: (ARCO_TEXT)
            color_down: (ARCO_TEXT)
            color_disabled: (ARCO_DISABLED)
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

    // The main action of a screen: blue, full height, rounded.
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
            uniform theme_disabled: (ARCO_DISABLED)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, 7.0);
                let color = mix(self.base, self.pressed, self.down);
                sdf.fill(mix(self.theme_disabled, color, self.enabled));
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
            pressed: (ARCO_PRIMARY_SOFT)
            uniform theme_surface_muted: (ARCO_SURFACE_MUTED)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, 7.0);
                let color = mix(self.base, self.pressed, self.down);
                sdf.fill(mix(self.theme_surface_muted, color, self.enabled));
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
            uniform theme_border: (ARCO_BORDER)
            uniform theme_surface_muted: (ARCO_SURFACE_MUTED)
            uniform theme_surface: (ARCO_SURFACE)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(1.0, 1.0, self.rect_size.x - 2.0, self.rect_size.y - 2.0, 6.0);
                sdf.fill_keep(mix(self.theme_surface, self.theme_surface_muted, self.down));
                sdf.stroke(self.theme_border, 1.0);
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
            uniform theme_border: (ARCO_BORDER)
            uniform theme_surface_muted: (ARCO_SURFACE_MUTED)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.rect_size.y * 0.25);
                sdf.fill(mix(self.theme_surface_muted, self.theme_border, self.down));
                return sdf.result;
            }
        }
    }

    // A round icon button, like the back and menu buttons of the header.
    pub IconButton = <Button> {
        width: 40, height: 40
        padding: 0, margin: 0
        spacing: 0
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
            uniform theme_border: (ARCO_BORDER)
            uniform theme_surface_muted: (ARCO_SURFACE_MUTED)
            uniform theme_surface: (ARCO_SURFACE)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                let radius = min(self.rect_size.x, self.rect_size.y) * 0.5 - 1.0;
                sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, radius);
                sdf.fill_keep(mix(self.theme_surface, self.theme_surface_muted, self.down));
                sdf.stroke(self.theme_border, 1.0);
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
            uniform theme_surface_muted: (ARCO_SURFACE_MUTED)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, min(self.rect_size.x, self.rect_size.y) * 0.5 - 1.0);
                sdf.fill(mix(#FFFFFF00, self.theme_surface_muted, self.down));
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
            uniform theme_line: (ARCO_LINE)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.5, 0.5, self.rect_size.x - 1.0, self.rect_size.y - 1.0, 7.0);
                sdf.fill_keep(self.color);
                sdf.stroke(self.theme_line, 1.0);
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
        draw_selection: { color: (ARCO_SELECTION), color_hover: (ARCO_SELECTION), color_focus: (ARCO_SELECTION) }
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
            uniform theme_border: (ARCO_BORDER)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.rect_size.y * 0.25);
                sdf.fill(mix(self.base, self.theme_border, self.down));
                return sdf.result;
            }
        }
    }

    // Kettu's settings group: a white card with 15dp corners, a hairline and a soft contact
    // shadow. The shadow stays inside the card's own rectangle, in its last 1.5 units, so one
    // quad draws it all.
    pub GroupCard = <View> {
        width: Fill, height: Fit
        flow: Down
        padding: {bottom: 1.5}
        show_bg: true
        draw_bg: {
            color: (ARCO_SURFACE)
            uniform radius: (ARCO_RADIUS_GROUP)
            uniform rim: (ARCO_HAIRLINE)
            fn pixel(self) -> vec4 {
                let size = self.rect_size;
                let p = self.pos * size;
                let shade = Sdf2d::viewport(p);
                shade.box(0.5, 1.5, size.x - 1.0, size.y - 2.0, self.radius);
                let k = clamp(1.0 - shade.shape * 0.6, 0.0, 1.0);
                let sdf = Sdf2d::viewport(p);
                sdf.clear(vec4(0.0, 0.0, 0.0, 0.05 * k * k));
                sdf.box(0.5, 0.5, size.x - 1.0, size.y - 2.0, self.radius);
                sdf.fill_keep(self.color);
                sdf.stroke(self.rim, 0.4);
                return sdf.result;
            }
        }
    }

    // A hairline between the rows of a group, starting past their 24-unit icon column.
    pub RowDivider = <View> {
        width: Fill, height: 1
        margin: {left: 50}
        show_bg: true
        draw_bg: { color: (ARCO_HAIRLINE_SOFT) }
    }

    // A full-width hairline inside a card or menu.
    pub Hairline = <View> {
        width: Fill, height: 1
        show_bg: true
        draw_bg: { color: (ARCO_HAIRLINE_SOFT) }
    }

    // Kettu's plan limit ring: a 2.3-unit track and, clockwise from twelve o'clock, the used
    // share in the colour of its tier, with round ends. Set `share` (0 to 1) and `tone`.
    pub LimitRing = <View> {
        width: 15, height: 15
        show_bg: true
        draw_bg: {
            instance share: 0.0
            instance tone: (ARCO_LIMIT_OK)
            fn pixel(self) -> vec4 {
                let size = self.rect_size;
                let p = self.pos * size - size * 0.5;
                let stroke = 2.3;
                let radius = min(size.x, size.y) * 0.5 - stroke * 0.5;
                let aa = 1.0 / length(vec2(length(dFdx(p)), length(dFdy(p))));
                let ring = abs(length(p) - radius) - stroke * 0.5;
                let track = clamp(0.5 - ring * aa, 0.0, 1.0) * 0.09;
                // The turn of this pixel, clockwise from twelve o'clock, from 0 to 1.
                let turn = fract(atan(p.x, -p.y) / 6.2831853 + 1.0);
                let angle = 6.2831853 * self.share;
                let start = vec2(0.0, -radius);
                let end = vec2(sin(angle), -cos(angle)) * radius;
                let caps = min(length(p - start), length(p - end)) - stroke * 0.5;
                let band = ring + step(self.share, turn) * 1000.0;
                let arc = clamp(0.5 - min(band, caps) * aa, 0.0, 1.0) * step(0.001, self.share);
                return vec4(self.tone.xyz * arc, arc + track * (1.0 - arc));
            }
        }
    }

    // Kettu's context pie: the whole disc faint, and clockwise from twelve o'clock the used
    // share in full. The wedge is inside both half planes of its edges up to half a turn, and
    // inside either beyond. Set `share` (0 to 1) and `tone`.
    pub ContextPie = <View> {
        width: 15, height: 15
        show_bg: true
        draw_bg: {
            instance share: 0.0
            instance tone: (ARCO_USAGE_GREEN)
            fn pixel(self) -> vec4 {
                let size = self.rect_size;
                let p = self.pos * size - size * 0.5;
                let radius = min(size.x, size.y) * 0.5;
                let aa = 1.0 / length(vec2(length(dFdx(p)), length(dFdy(p))));
                let disc = clamp(0.5 - (length(p) - radius) * aa, 0.0, 1.0);
                let angle = 6.2831853 * self.share;
                let end = vec2(sin(angle), -cos(angle));
                let after_start = p.x;
                let before_end = p.x * end.y - p.y * end.x;
                let narrow = max(-after_start, -before_end);
                let wide = min(-after_start, -before_end);
                let edge = mix(narrow, wide, step(0.5, self.share));
                let wedge = disc * clamp(0.5 - edge * aa, 0.0, 1.0) * step(0.001, self.share);
                wedge = max(wedge, disc * step(0.999, self.share));
                let alpha = wedge + disc * 0.2 * (1.0 - wedge);
                return vec4(self.tone.xyz * alpha, alpha);
            }
        }
    }

    // Kettu's connection signal: a filled dot, or a ring while the computer is offline.
    pub SignalDot = <View> {
        width: 5, height: 5
        show_bg: true
        draw_bg: {
            color: (ARCO_ONLINE)
            instance hollow: 0.0
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                let c = self.rect_size * 0.5;
                let r = min(c.x, c.y);
                if self.hollow > 0.5 {
                    sdf.circle(c.x, c.y, r - 0.6);
                    sdf.stroke(self.color, 0.6);
                } else {
                    sdf.circle(c.x, c.y, r);
                    sdf.fill(self.color);
                }
                return sdf.result;
            }
        }
    }
}

// Rust-drawn controls share the UI thread with Makepad's active live palette.
thread_local! {
    static DARK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn is_dark() -> bool {
    DARK.get()
}

pub fn set_dark(dark: bool) {
    DARK.set(dark);
}

/// Map runtime status, file diff and button colours to the active palette.
fn dark_rgb(hex: u32) -> u32 {
    match hex {
        0xFFFFFF => 0x141416,
        0xF6F6F7 => 0x0E0E10,
        0x1C1C1E | 0x1F1F1F => 0xE9E9EA,
        0x5C5C5C | 0x34465C => 0xABABAD,
        0x697380 | 0x6E6E6E | 0x707078 => 0x98989B,
        0x9A9A9A => 0x77777A,
        0xB0B0B0 => 0x5E5E62,
        0xE2E2E4 => 0x3C3C3F,
        0xF1F3F6 | 0xF4F4F5 | 0xEDF3FC => 0x2A2A2D,
        0x0060E2 | 0x007AFF | 0x1769D1 => 0x5B9AFF,
        0x0A59CC => 0xA3C6FF,
        0xE7F2FF | 0xE8F0FC | 0xE9F1FC | 0xEAF2FF | 0xEDF2FF | 0xEEF4FD => 0x21304B,
        0xDCFAE6 | 0xE1F7EC | 0xEAF1ED => 0x1C2B25,
        0xFFE8E8 | 0xFFEBEB | 0xFAF3F2 => 0x2D2022,
        0xFFF1DB | 0xF9F4E6 => 0x2D281C,
        0x936600 | 0xD87600 => 0xD9B463,
        0x22A06B => 0x3FBF86,
        0x2E7550 => 0x6FBF8F,
        0xDC3F3A | 0xDB3B34 => 0xE5605A,
        0xAC3B2D => 0xEA8A7D,
        0x7C3AED => 0xB79CFF,
        0x2A78D6 => 0x3987E5,
        0x2B9A3F => 0x4CC15A,
        0xD46A00 => 0xF2A03D,
        0xE5A000 => 0xD4A017,
        _ => hex,
    }
}

pub fn stop_colors() -> (Vec4, Vec4) {
    let ink = rgb(ARCO_BG);
    let fill = rgb(if is_dark() { 0xECECEE } else { 0x1B1C1F });
    (fill, ink)
}

pub const ARCO_PRIMARY_INK: u32 = 0x0A59CC;
pub const ARCO_PRIMARY_SOFT: u32 = 0xEAF2FF;
pub const ARCO_DANGER: u32 = 0xDC3F3A;
pub const ARCO_DANGER_SOFT: u32 = 0xFAF3F2;
pub const ARCO_WARNING: u32 = 0x936600;
pub const ARCO_WARNING_BG: u32 = 0xF9F4E6;
pub const ARCO_TEXT: u32 = 0x1F1F1F;
pub const ARCO_TEXT2: u32 = 0x5C5C5C;
pub const ARCO_MUTED: u32 = 0x6E6E6E;
pub const ARCO_ONLINE: u32 = 0x2FB26A;
pub const ARCO_SUCCESS_INK: u32 = 0x2E7550;
pub const ARCO_SUCCESS_TINT: u32 = 0xEAF1ED;
pub const ARCO_SUBTLE: u32 = 0xF4F4F5;
pub const ARCO_DISABLED: u32 = 0xB0B0B0;
pub const ARCO_DESK: u32 = 0xF6F6F7;
pub const ARCO_BG: u32 = 0xFFFFFF;

/// An opaque colour from its hex code.
pub fn rgb(hex: u32) -> Vec4 {
    rgba(hex, 1.0)
}

/// A colour from its hex code and an alpha.
pub fn rgba(hex: u32, alpha: f32) -> Vec4 {
    if is_dark() && hex == 0 {
        return vec4(1., 1., 1., alpha * 1.5);
    }
    let hex = if is_dark() { dark_rgb(hex) } else { hex };
    fixed_color(hex, alpha)
}

pub fn fixed_color(hex: u32, alpha: f32) -> Vec4 {
    let channel = |shift: u32| ((hex >> shift) & 0xFF) as f32 / 255.0;
    vec4(channel(16), channel(8), channel(0), alpha)
}

/// The tier colour of a plan limit's used share, like Kettu's ring: below 70%, from 70% and
/// from 90% used.
pub fn limit_tone(percent: u32) -> Vec4 {
    rgb(match percent {
        0..70 => 0x2A78D6,
        70..90 => 0xE5A000,
        _ => 0xDC3F3A,
    })
}

/// The tier colour of a context share, like Kettu's pie: below 50%, 80% and 95%, and beyond.
pub fn context_tone(percent: u32) -> Vec4 {
    rgb(match percent {
        0..50 => 0x2B9A3F,
        50..80 => 0x2A78D6,
        80..95 => 0xD46A00,
        _ => 0xDC3F3A,
    })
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

#[cfg(test)]
mod palette_tests {
    use super::*;

    #[test]
    fn switching_restores_ink_and_preserves_brand_marks() {
        let light = rgb(ARCO_TEXT);
        let mark = crate::screens::threads::agent_color("codex");
        set_dark(true);
        let dark = rgb(ARCO_TEXT);
        let bg = rgb(ARCO_BG);
        let stop = stop_colors();
        let night_mark = crate::screens::threads::agent_color("codex");
        set_dark(false);
        assert_eq!(light, rgb(ARCO_TEXT));
        assert_eq!(dark, fixed_color(0xE9E9EA, 1.));
        assert_eq!(bg, fixed_color(0x141416, 1.));
        assert_eq!(stop.1, bg);
        assert!(stop.0.x > 0.9);
        assert_eq!(mark, night_mark);
    }
}
