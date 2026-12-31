//! The look of the app: type, colors by role, and the controls every screen shares.
//!
//! It follows Apple's Human Interface Guidelines: grouped pages with inset cards, continuous
//! corners, hairlines in place of borders, one accent color, glass controls over the content and
//! the system type scale. The active palette (`palette_light.rs`, `palette_dark.rs`) supplies the
//! colors; screens name a role and never a value.
//!
//! Sizes are layout units (dp on Android, points on iOS). Type is given in Makepad's points,
//! which are 4/3 of a layout unit: a text of 16 units has size 12.

use makepad_widgets::*;

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;

    // The type scale, with the size in layout units.
    // 31: the title of a page.
    pub ARCO_SIZE_LARGE = 23.25
    // 21: the title of a sheet or a card that stands alone.
    pub ARCO_SIZE_TITLE = 15.75
    // 17: navigation titles.
    pub ARCO_SIZE_HEAD = 12.75
    // 16: text, the titles of rows and the rows of menus.
    pub ARCO_SIZE_BODY = 12.0
    pub ARCO_SIZE_ROW = 12.0
    // 15: values, buttons inside rows.
    pub ARCO_SIZE_PILL = 11.25
    // 14: the line under a title.
    pub ARCO_SIZE_SUB = 10.5
    // 13: headings of groups, footnotes and times.
    pub ARCO_SIZE_SECTION = 9.75
    pub ARCO_SIZE_FACTS = 9.75
    // 12: captions.
    pub ARCO_SIZE_META = 9.0
    // 11: badges and the labels of the tab bar.
    pub ARCO_SIZE_TAG = 8.25

    // Corners of the shapes with continuous corners, in layout units.
    pub ARCO_CORNER_SHEET = 30.0
    pub ARCO_CORNER_CARD = 20.0
    pub ARCO_CORNER_FIELD = 13.0
    pub ARCO_CORNER_TILE = 8.5

    // Radii for `Sdf2d::box`, which draws twice the given radius (see AGENTS.md).
    pub ARCO_RADIUS_FIELD = 12.0
    pub ARCO_RADIUS_MENU = 14.0
    pub ARCO_RADIUS_GROUP = 9.5
    pub ARCO_RADIUS_ROW = 7.0
    pub ARCO_RADIUS_CONTROL = 5.0

    // Latin and Han in one face: the letters and digits of Inter, the characters of Noto Sans SC
    // (see `fonts.py`). Text that mixes them is shaped once.
    // Reuse Makepad's existing font paths so desktop and phone share the subset.
    // The font's line box ends at -0.20 em and the Latin "g" reaches -0.216 em: without a little
    // more room the last line of a label is cut flat at the bottom.
    pub ConversationBody = {
        font_family: {
            prose = font(
                "crate://makepad_fonts_chinese_regular/resources/LXGWWenKaiRegular.ttf",
                "crate://makepad_fonts_chinese_regular_2/resources/LXGWWenKaiRegular.ttf.2",
                0.0, -0.02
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
                0.0, -0.02
            )
            latin = font("crate://makepad_widgets/resources/IBMPlexSans-SemiBold.ttf", -0.1, 0.0)
        }
    }

    // Roboto's line box is 2400/2048 em. At 16 sp, 1.408 gives a 26.4 sp baseline step.
    pub ChatBody = <ConversationBody> {
        font_family: {
            prose = font("crate://self/resources/fonts/RobotoChat-Regular.ttf", 0.0, 0.0)
            latin = font(
                "crate://makepad_fonts_chinese_regular/resources/LXGWWenKaiRegular.ttf",
                "crate://makepad_fonts_chinese_regular_2/resources/LXGWWenKaiRegular.ttf.2",
                0.0, -0.02
            )
        }
        line_spacing: 1.408
    }

    pub ChatStrong = <ConversationStrong> {
        font_family: {
            prose = font("crate://self/resources/fonts/RobotoChat-SemiBold.ttf", 0.0, 0.0)
            latin = font(
                "crate://makepad_fonts_chinese_bold/resources/LXGWWenKaiBold.ttf",
                "crate://makepad_fonts_chinese_bold_2/resources/LXGWWenKaiBold.ttf.2",
                0.0, -0.02
            )
        }
        line_spacing: 1.408
    }

    // The same faces for the interface, where most text takes one line.
    pub ArcoRegular = <ConversationBody> { line_spacing: 1.24 }
    pub ArcoStrong = <ConversationStrong> { line_spacing: 1.24 }

    // Code and tool output. The Han and emoji fonts stay behind the monospace letters, so other
    // scripts in a command's output are readable too.
    pub ARCO_FONT_CODE = <ConversationBody> {
        font_family: {
            prose = font("crate://self/resources/fonts/GeistMono-Regular.ttf", 0.0, 0.0)
            latin = font(
                "crate://makepad_fonts_chinese_regular/resources/LXGWWenKaiRegular.ttf",
                "crate://makepad_fonts_chinese_regular_2/resources/LXGWWenKaiRegular.ttf.2",
                0.0, 0.0
            )
        }
        font_size: 9.0
        line_spacing: 1.42
    }

    // --- text ---------------------------------------------------------------------------------

    pub ArcoText = <Label> {
        padding: 0, margin: 0
        width: Fit, height: Fit
        draw_text: {
            color: (ARCO_TEXT)
            text_style: <ConversationBody> { font_size: (ARCO_SIZE_BODY), line_spacing: 1.36 }
        }
    }

    // One line, cut with an ellipsis where its room ends.
    pub LineText = <ArcoText> {
        width: Fill
        flow: Right
        draw_text: { text_style: <ArcoRegular> { font_size: (ARCO_SIZE_BODY) } }
    }

    pub LargeTitle = <ArcoText> {
        draw_text: { text_style: <ConversationStrong> { font_size: (ARCO_SIZE_LARGE), line_spacing: 1.16 } }
    }

    pub TitleText = <ArcoText> {
        draw_text: { text_style: <ConversationStrong> { font_size: (ARCO_SIZE_HEAD), line_spacing: 1.22 } }
    }

    pub StrongText = <ArcoText> {
        draw_text: { text_style: <ConversationStrong> { font_size: (ARCO_SIZE_BODY), line_spacing: 1.24 } }
    }

    pub MutedText = <ArcoText> {
        draw_text: {
            color: (ARCO_MUTED)
            text_style: <ConversationBody> { font_size: (ARCO_SIZE_FACTS), line_spacing: 1.36 }
        }
    }

    pub SmallText = <ArcoText> {
        draw_text: {
            color: (ARCO_MUTED)
            text_style: <ConversationBody> { font_size: 8.5, line_spacing: 1.25 }
        }
    }

    pub ErrorText = <ArcoText> {
        draw_text: { color: (ARCO_DANGER) }
    }

    // --- icons --------------------------------------------------------------------------------

    // The icons share one square (see `resources/icons/import.py`), so one size fits all.
    pub Symbol = <Icon> {
        width: Fit, height: Fit
        icon_walk: { width: 22, height: 22, margin: 0 }
        draw_icon: { color: (ARCO_ICON) }
    }

    pub ChevronMark = <Symbol> {
        icon_walk: { width: 14, height: 14 }
        draw_icon: { svg_file: dep("crate://self/resources/icons/next.svg"), color: (ARCO_FAINT) }
    }

    pub CheckMark = <Symbol> {
        icon_walk: { width: 24, height: 24 }
        draw_icon: { svg_file: dep("crate://self/resources/icons/check.svg"), color: (ARCO_PRIMARY) }
    }

    // The symbols Rust picks by name, see [`symbol`].
    pub SymbolSet = {{SymbolSet}} {
        agents: dep("crate://self/resources/icons/agent.svg"),
        archive: dep("crate://self/resources/icons/archive.svg"),
        bell: dep("crate://self/resources/icons/bell.svg"),
        branch: dep("crate://self/resources/icons/branch.svg"),
        changes: dep("crate://self/resources/icons/changes.svg"),
        chat: dep("crate://self/resources/icons/chat.svg"),
        computer: dep("crate://self/resources/icons/computer.svg"),
        copy: dep("crate://self/resources/icons/copy.svg"),
        done: dep("crate://self/resources/icons/done.svg"),
        download: dep("crate://self/resources/icons/download.svg"),
        edit: dep("crate://self/resources/icons/edit.svg"),
        failed: dep("crate://self/resources/icons/failed.svg"),
        file: dep("crate://self/resources/icons/file.svg"),
        folder: dep("crate://self/resources/icons/folder.svg"),
        fork: dep("crate://self/resources/icons/branch.svg"),
        globe: dep("crate://self/resources/icons/globe.svg"),
        hide: dep("crate://self/resources/icons/hide.svg"),
        image: dep("crate://self/resources/icons/image.svg"),
        info: dep("crate://self/resources/icons/info.svg"),
        link: dep("crate://self/resources/icons/link.svg"),
        lock: dep("crate://self/resources/icons/lock.svg"),
        logo_amp: dep("crate://self/resources/icons/logo-amp.svg"),
        logo_antigravity: dep("crate://self/resources/icons/logo-antigravity.svg"),
        logo_auggie: dep("crate://self/resources/icons/logo-auggie.svg"),
        logo_claude: dep("crate://self/resources/icons/logo-claude.svg"),
        logo_cline: dep("crate://self/resources/icons/logo-cline.svg"),
        logo_codebuddy: dep("crate://self/resources/icons/logo-codebuddy.svg"),
        logo_codex: dep("crate://self/resources/icons/logo-codex.svg"),
        logo_copilot: dep("crate://self/resources/icons/logo-copilot.svg"),
        logo_cursor: dep("crate://self/resources/icons/logo-cursor.svg"),
        logo_deepseek: dep("crate://self/resources/icons/logo-deepseek.svg"),
        logo_devin: dep("crate://self/resources/icons/logo-devin.svg"),
        logo_droid: dep("crate://self/resources/icons/logo-droid.svg"),
        logo_gemini: dep("crate://self/resources/icons/logo-gemini.svg"),
        logo_goose: dep("crate://self/resources/icons/logo-goose.svg"),
        logo_grok: dep("crate://self/resources/icons/logo-grok.svg"),
        logo_kilo: dep("crate://self/resources/icons/logo-kilo.svg"),
        logo_kimi: dep("crate://self/resources/icons/logo-kimi.svg"),
        logo_kiro: dep("crate://self/resources/icons/logo-kiro.svg"),
        logo_opencode: dep("crate://self/resources/icons/logo-opencode.svg"),
        logo_pi: dep("crate://self/resources/icons/logo-pi.svg"),
        logo_qwen_code: dep("crate://self/resources/icons/logo-qwen-code.svg"),
        logo_vibe: dep("crate://self/resources/icons/logo-vibe.svg"),
        mic: dep("crate://self/resources/icons/mic.svg"),
        moon: dep("crate://self/resources/icons/moon.svg"),
        more: dep("crate://self/resources/icons/more.svg"),
        pending: dep("crate://self/resources/icons/pending.svg"),
        phone: dep("crate://self/resources/icons/phone.svg"),
        pin: dep("crate://self/resources/icons/pin.svg"),
        play: dep("crate://self/resources/icons/play.svg"),
        prompts: dep("crate://self/resources/icons/prompts.svg"),
        relay: dep("crate://self/resources/icons/relay.svg"),
        remove: dep("crate://self/resources/icons/remove.svg"),
        running: dep("crate://self/resources/icons/running.svg"),
        search: dep("crate://self/resources/icons/search.svg"),
        select: dep("crate://self/resources/icons/select.svg"),
        select_text: dep("crate://self/resources/icons/select_text.svg"),
        send_back: dep("crate://self/resources/icons/send_back.svg"),
        share: dep("crate://self/resources/icons/share.svg"),
        shield: dep("crate://self/resources/icons/shield.svg"),
        side: dep("crate://self/resources/icons/chat.svg"),
        signal: dep("crate://self/resources/icons/signal.svg"),
        stop: dep("crate://self/resources/icons/stop.svg"),
        sun: dep("crate://self/resources/icons/sun.svg"),
        text_size: dep("crate://self/resources/icons/text_size.svg"),
        touch: dep("crate://self/resources/icons/touch.svg"),
        tray: dep("crate://self/resources/icons/tray.svg"),
        undo: dep("crate://self/resources/icons/undo.svg"),
        unpin: dep("crate://self/resources/icons/unpin.svg"),
        usage: dep("crate://self/resources/icons/usage.svg"),
        waiting: dep("crate://self/resources/icons/waiting.svg"),
        workflow: dep("crate://self/resources/icons/workflow.svg"),
        write: dep("crate://self/resources/icons/write.svg"),
    }

    // --- shapes -------------------------------------------------------------------------------

    // A shape with continuous corners: the curve starts gently, as on iOS, not as an arc.
    pub SmoothView = <View> {
        show_bg: true
        draw_bg: {
            color: (ARCO_SURFACE)
            uniform corner: (ARCO_CORNER_CARD)
            // How far `p` is from the shape of `size` at the origin; negative inside.
            fn shape(self, p: vec2, size: vec2, corner: float) -> float {
                let r = min(corner * 1.2, min(size.x, size.y) * 0.5);
                let q = abs(p - size * 0.5) - size * 0.5 + vec2(r, r);
                let x = max(q.x, 0.0);
                let y = max(q.y, 0.0);
                return pow(pow(x, 2.5) + pow(y, 2.5), 0.4) + min(max(q.x, q.y), 0.0) - r;
            }
            // The size of one device pixel in layout units.
            fn px_size(self, p: vec2) -> float {
                return max(length(dFdy(p)), 0.001);
            }
            fn pixel(self) -> vec4 {
                let p = self.pos * self.rect_size;
                let a = clamp(0.5 - self.shape(p, self.rect_size, self.corner) / self.px_size(p), 0.0, 1.0) * self.color.w;
                return vec4(self.color.xyz * a, a);
            }
        }
    }

    // A card of a grouped page.
    pub GroupCard = <SmoothView> {
        width: Fill, height: Fit
        flow: Down
    }

    // A small tile of a system color holding a white symbol, in front of a row.
    pub SymbolTile = <SmoothView> {
        width: 30, height: 30
        align: {x: 0.5, y: 0.5}
        draw_bg: { color: (ARCO_BLUE), corner: (ARCO_CORNER_TILE) }
        icon = <Symbol> {
            icon_walk: { width: 20, height: 20 }
            draw_icon: { color: #FFFFFF }
        }
    }

    // A row of a grouped page. Rows of one group stand on each other and look like one card:
    // `first` rounds its top, `last` its bottom, and a hairline from `inset` parts it from the
    // next. Pressed, it turns grey, after a moment so that a scroll does not flash.
    pub GroupRow = <SmoothView> {
        width: Fill, height: Fit
        margin: {left: 16, right: 16}
        padding: {left: 16, right: 16, top: 11, bottom: 11}
        spacing: 12
        align: {y: 0.5}
        draw_bg: {
            instance first: 1.0
            instance last: 1.0
            instance hover: 0.0
            instance down: 0.0
            uniform inset: 16.0
            uniform pressed: (ARCO_ROW_DOWN)
            uniform line: (ARCO_SEPARATOR)
            fn pixel(self) -> vec4 {
                let size = self.rect_size;
                let p = self.pos * size;
                let px = self.px_size(p);
                let above = self.corner * 3.0 * (1.0 - self.first);
                let below = self.corner * 3.0 * (1.0 - self.last);
                let edge = self.shape(p + vec2(0.0, above), size + vec2(0.0, above + below), self.corner);
                let fill = mix(self.color, self.pressed, self.down);
                let part = step(size.y - px, p.y) * step(self.inset, p.x) * (1.0 - self.last) * self.line.w;
                let a = clamp(0.5 - edge / px, 0.0, 1.0) * fill.w;
                return vec4(mix(fill.xyz, self.line.xyz, part) * a, a);
            }
        }
    }

    pub TapGroupRow = <GroupRow> {
        cursor: Hand
        animator: {
            hover = {
                default: off
                off = { from: {all: Forward {duration: 0.0}}, apply: { draw_bg: { hover: 0.0 } } }
                on = { from: {all: Forward {duration: 0.0}}, apply: { draw_bg: { hover: 1.0 } } }
            }
            down = {
                default: off
                off = { from: {all: Forward {duration: 0.22}}, apply: { draw_bg: { down: 0.0 } } }
                on = { from: {all: Forward {duration: 0.12}}, ease: InCubic, apply: { draw_bg: { down: 1.0 } } }
            }
        }
    }

    // A file or a folder: its symbol, the name over where it is, and a word at the end.
    pub EntryRow = <TapGroupRow> {
        padding: {left: 14, right: 14, top: 9, bottom: 9}
        draw_bg: { inset: 54.0 }
        icon = <Symbol> {
            icon_walk: { width: 28, height: 28 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/file.svg") }
        }
        <View> {
            width: Fill, height: Fit { min: 30 }
            flow: Down, spacing: 1
            align: {y: 0.5}
            name = <LineText> {}
            place_box = <View> {
                visible: false
                width: Fill, height: Fit
                place = <LineText> { draw_text: { color: (ARCO_MUTED), text_style: { font_size: (ARCO_SIZE_FACTS) } } }
            }
        }
        tag = <Label> {
            padding: 0
            draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } }
        }
    }

    pub FolderEntryRow = <EntryRow> {
        icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/folder_fill.svg"), color: (ARCO_FOLDER) } }
        // Named, or it would take the place of the first unnamed child above.
        chevron = <ChevronMark> {}
    }

    // A line about a list, over it or at its end.
    pub ListNote = <View> {
        width: Fill, height: Fit
        padding: {left: 32, right: 32, top: 8, bottom: 8}
        text = <MutedText> { width: Fill }
    }

    // A hairline between the rows of a card, one device pixel high, starting at their text.
    pub RowDivider = <View> {
        width: Fill, height: 1
        margin: {left: 58}
        show_bg: true
        draw_bg: {
            color: (ARCO_SEPARATOR)
            fn pixel(self) -> vec4 {
                let p = self.pos * self.rect_size;
                let a = self.color.w * step(self.rect_size.y - max(length(dFdy(p)), 0.001), p.y);
                return vec4(self.color.xyz * a, a);
            }
        }
    }

    // A hairline across a card or menu.
    pub Hairline = <RowDivider> { margin: 0 }

    // The title of a tab's page.
    pub PageTitleRow = <View> {
        width: Fill, height: Fit
        padding: {left: 20, right: 16, top: 2, bottom: 8}
        align: {y: 0.5}, spacing: 8
    }

    // The heading over a group.
    pub SectionTitle = <View> {
        width: Fill, height: Fit
        padding: {left: 32, right: 32, top: 18, bottom: 7}
        spacing: 6
        align: {y: 0.5}
        text = <ArcoText> {
            draw_text: {
                color: (ARCO_MUTED)
                text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SECTION) }
            }
        }
        count = <ArcoText> {
            draw_text: {
                color: (ARCO_FAINT)
                text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SECTION) }
            }
        }
    }

    // A card that stands alone, such as a dialog.
    pub Card = <SmoothView> {
        width: Fill, height: Fit
        flow: Down, spacing: 10
        padding: 20
        draw_bg: { corner: (ARCO_CORNER_SHEET) }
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
        icon = <Symbol> { draw_icon: { color: (ARCO_PRIMARY) } }
    }

    // An image with rounded corners. Set `width` and `height` from its pixel size; the texture
    // stretches to them.
    pub RoundImage = <Image> {
        width: 64, height: 64
        fit: Stretch
        draw_bg: {
            uniform radius: 6.0
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.radius);
                let color = self.get_color();
                sdf.fill(vec4(color.xyz, color.w * self.opacity));
                return sdf.result;
            }
        }
    }

    // A capsule with a word about a state, like "Read-only".
    pub Tag = <RoundedView> {
        width: Fit, height: Fit
        padding: {left: 8, right: 8, top: 3, bottom: 3}
        draw_bg: { color: (ARCO_FILL), border_radius: 5.0 }
        text = <ArcoText> {
            draw_text: { color: (ARCO_MUTED), text_style: <ArcoStrong> { font_size: 8.25 } }
        }
    }

    pub Spacer = <View> { width: Fill, height: Fill }

    // --- glass --------------------------------------------------------------------------------

    // A round control floating over the page: clear glass with a bright rim and a soft shadow.
    // Its 44-unit square is the touch target, the disc takes 40 of it.
    pub GlassButton = <Button> {
        width: 44, height: 44
        padding: 0, margin: 0
        // Without spacing the empty label takes no room, so the icon sits in the middle.
        spacing: 0
        text: ""
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 22, height: 22, margin: 0 }
        draw_icon: {
            color: (ARCO_TEXT)
            color_hover: (ARCO_TEXT)
            color_down: (ARCO_TEXT)
            color_focus: (ARCO_TEXT)
            color_disabled: (ARCO_DISABLED)
        }
        draw_bg: {
            uniform glass: (ARCO_GLASS)
            uniform glass_on: (ARCO_GLASS_ON)
            uniform rim: (ARCO_GLASS_RIM)
            uniform shadow: (ARCO_SHADOW)
            fn pixel(self) -> vec4 {
                let p = self.pos * self.rect_size;
                let c = self.rect_size * 0.5;
                let fall = clamp(1.0 - (length(p - c - vec2(0.0, 1.0)) - 17.5) / 4.5, 0.0, 1.0);
                let sdf = Sdf2d::viewport(p);
                sdf.clear(vec4(0.0, 0.0, 0.0, self.shadow.w * fall * fall));
                sdf.circle(c.x, c.y, 19.5);
                sdf.fill_keep(self.glass);
                sdf.fill_keep(mix(#00000000, self.glass_on, self.down));
                sdf.stroke(self.rim, 0.35);
                return sdf.result;
            }
        }
    }

    // The same control without its disc, inside a bar that is glass already.
    pub ToolbarButton = <GlassButton> {
        draw_icon: {
            color: (ARCO_PRIMARY)
            color_hover: (ARCO_PRIMARY)
            color_focus: (ARCO_PRIMARY)
            color_down: (ARCO_PRIMARY_DOWN)
            color_disabled: (ARCO_DISABLED)
        }
        draw_bg: {
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, 19.0);
                sdf.fill(mix(#00000000, self.glass_on, self.down));
                return sdf.result;
            }
        }
    }

    // --- buttons ------------------------------------------------------------------------------

    // The main action of a screen: a capsule in the accent color.
    pub ArcoButton = <Button> {
        width: Fit, height: 50
        padding: {left: 22, right: 22, top: 0, bottom: 0}
        margin: 0
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 21, height: 21, margin: {right: 6} }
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
            text_style: <ArcoStrong> { font_size: (ARCO_SIZE_BODY) }
        }
        draw_bg: {
            instance enabled: 1.0
            uniform base: (ARCO_ACCENT)
            uniform pressed: (ARCO_ACCENT_DOWN)
            uniform theme_disabled: (ARCO_DISABLED)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.rect_size.y * 0.25);
                let color = mix(self.base, self.pressed, self.down);
                sdf.fill(mix(self.theme_disabled, color, self.enabled));
                return sdf.result;
            }
        }
    }

    // A second action beside it: the accent on a tint of itself.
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
            theme_disabled: (ARCO_FILL)
        }
    }

    pub DangerButton = <ArcoButton> {
        draw_bg: { base: (ARCO_DANGER), pressed: #xD7302A }
    }

    // A neutral action: grey fill, plain text.
    pub QuietButton = <Button> {
        width: Fit, height: 40
        padding: {left: 16, right: 16, top: 0, bottom: 0}
        margin: 0
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 18, height: 18, margin: {right: 6} }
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
            text_style: <ArcoStrong> { font_size: (ARCO_SIZE_PILL) }
        }
        draw_bg: {
            instance enabled: 1.0
            uniform base: (ARCO_FILL)
            uniform pressed: (ARCO_PRESS)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.rect_size.y * 0.25);
                sdf.fill_keep(self.base);
                sdf.fill(mix(#00000000, self.pressed, self.down));
                return sdf.result;
            }
        }
    }

    // A capsule for option values and small inline choices. Chosen, it takes the accent.
    pub ChipButton = <Button> {
        width: Fit, height: 34
        padding: {left: 14, right: 14, top: 0, bottom: 0}
        margin: 0
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 16, height: 16, margin: {right: 5} }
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
            text_style: <ArcoStrong> { font_size: 10.5 }
        }
        draw_bg: {
            instance enabled: 1.0
            instance chosen: 0.0
            uniform base: (ARCO_SURFACE)
            uniform picked: (ARCO_PRIMARY)
            uniform pressed: (ARCO_PRESS)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.rect_size.y * 0.25);
                sdf.fill_keep(mix(self.base, self.picked, self.chosen));
                sdf.fill(mix(#00000000, self.pressed, self.down));
                return sdf.result;
            }
        }
    }

    // A round button on a page, such as the back button of the camera.
    pub IconButton = <Button> {
        width: 44, height: 44
        padding: 0, margin: 0
        spacing: 0
        text: ""
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 22, height: 22, margin: 0 }
        draw_icon: {
            color: (ARCO_TEXT)
            color_hover: (ARCO_TEXT)
            color_down: (ARCO_PRIMARY)
            color_focus: (ARCO_TEXT)
            color_disabled: (ARCO_FAINT)
        }
        draw_bg: {
            uniform base: (ARCO_FILL)
            uniform pressed: (ARCO_PRESS)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                let radius = min(self.rect_size.x, self.rect_size.y) * 0.5 - 2.0;
                sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, radius);
                sdf.fill_keep(self.base);
                sdf.fill(mix(#00000000, self.pressed, self.down));
                return sdf.result;
            }
        }
    }

    // An icon without a circle, for actions inside a card.
    pub PlainIconButton = <IconButton> {
        width: 40, height: 40
        icon_walk: { width: 20, height: 20 }
        draw_icon: { color: (ARCO_ICON), color_hover: (ARCO_ICON), color_focus: (ARCO_ICON) }
        draw_bg: { base: #00000000 }
    }

    // A word that acts inside a row, in the accent color.
    pub MiniButton = <Button> {
        width: Fit, height: 32
        padding: {left: 12, right: 12, top: 0, bottom: 0}
        margin: 0
        align: {x: 0.5, y: 0.5}
        icon_walk: { width: 15, height: 15, margin: {right: 4} }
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
            text_style: <ArcoStrong> { font_size: 10.5 }
        }
        draw_bg: {
            instance enabled: 1.0
            uniform base: (ARCO_PRIMARY_SOFT)
            uniform pressed: (ARCO_PRESS)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.rect_size.y * 0.25);
                sdf.fill_keep(self.base);
                sdf.fill(mix(#00000000, self.pressed, self.down));
                return sdf.result;
            }
        }
    }

    // One stop of a segmented control. The chosen one is a raised thumb, its soft shadow inside
    // its own rectangle.
    pub SegmentButton = <Button> {
        width: Fill, height: 34
        padding: {left: 4, right: 4, top: 0, bottom: 0}
        margin: 0
        align: {x: 0.5, y: 0.5}
        draw_text: {
            color: (ARCO_TEXT)
            color_hover: (ARCO_TEXT)
            color_down: (ARCO_TEXT)
            color_focus: (ARCO_TEXT)
            color_disabled: (ARCO_FAINT)
            text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SUB) }
        }
        draw_bg: {
            instance chosen: 0.0
            uniform thumb: (ARCO_RAISED)
            uniform shadow: (ARCO_SHADOW)
            uniform touch: (ARCO_HOVER)
            fn pixel(self) -> vec4 {
                let size = self.rect_size;
                let p = self.pos * size;
                let shade = Sdf2d::viewport(p);
                shade.box(1.5, 2.5, size.x - 3.0, size.y - 4.0, (size.y - 4.0) * 0.25);
                let k = clamp(1.0 - shade.shape * 0.5, 0.0, 1.0) * self.chosen;
                let sdf = Sdf2d::viewport(p);
                sdf.clear(vec4(0.0, 0.0, 0.0, self.shadow.w * k * k));
                sdf.box(1.5, 1.5, size.x - 3.0, size.y - 3.0, (size.y - 3.0) * 0.25);
                sdf.fill(mix(mix(#FFFFFF00, self.touch, self.down), self.thumb, self.chosen));
                return sdf.result;
            }
        }
    }

    pub SegmentTrack = <RoundedView> {
        width: Fill, height: Fit
        flow: Right
        padding: 1
        draw_bg: { color: (ARCO_FILL), border_radius: 9.0 }
    }

    // One tappable card of a list. Emits finger actions because it has a cursor.
    pub ListRow = <TapGroupRow> {
        flow: Down, spacing: 3
        margin: {left: 16, right: 16, top: 4, bottom: 4}
        padding: {left: 16, right: 14, top: 13, bottom: 13}
    }

    // --- input --------------------------------------------------------------------------------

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
            text_style: <ArcoRegular> { font_size: (ARCO_SIZE_BODY) }
            // Makepad draws a focused hint in the color of typed text.
            fn get_color(self) -> vec4 {
                return mix(mix(self.color, self.color_empty, self.empty), self.color_disabled, self.disabled);
            }
        }
        draw_bg: {
            uniform fill_color: (ARCO_FILL)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, 6.5);
                sdf.fill(self.fill_color);
                return sdf.result;
            }
        }
        draw_selection: { color: (ARCO_SELECTION), color_hover: (ARCO_SELECTION), color_focus: (ARCO_SELECTION) }
        draw_cursor: { color: (ARCO_PRIMARY) }
    }

    // --- meters -------------------------------------------------------------------------------

    // How much of a plan limit is used: a track and, clockwise from twelve o'clock, the used
    // share in the color of its tier, with round ends. Set `share` (0 to 1) and `tone`.
    pub LimitRing = <View> {
        width: 15, height: 15
        show_bg: true
        draw_bg: {
            instance share: 0.0
            instance tone: (ARCO_LIMIT_OK)
            uniform stroke: 2.4
            uniform track: 0.16
            fn pixel(self) -> vec4 {
                let size = self.rect_size;
                let p = self.pos * size - size * 0.5;
                let radius = min(size.x, size.y) * 0.5 - self.stroke * 0.5;
                let aa = 1.0 / length(vec2(length(dFdx(p)), length(dFdy(p))));
                let ring = abs(length(p) - radius) - self.stroke * 0.5;
                let track = clamp(0.5 - ring * aa, 0.0, 1.0) * self.track;
                // The turn of this pixel, clockwise from twelve o'clock, from 0 to 1.
                let turn = fract(atan(p.x, -p.y) / 6.2831853 + 1.0);
                let angle = 6.2831853 * self.share;
                let start = vec2(0.0, -radius);
                let end = vec2(sin(angle), -cos(angle)) * radius;
                let caps = min(length(p - start), length(p - end)) - self.stroke * 0.5;
                let band = ring + step(self.share, turn) * 1000.0;
                let arc = clamp(0.5 - min(band, caps) * aa, 0.0, 1.0) * step(0.001, self.share);
                let a = arc + track * (1.0 - arc);
                return vec4(self.tone.xyz * a, a);
            }
        }
    }

    // How full the context is: the whole disc faint, and clockwise from twelve o'clock the used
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

    // A horizontal share, round at both ends, on a faint track.
    pub ShareBar = <View> {
        width: Fill, height: 6
        show_bg: true
        draw_bg: {
            instance share: 0.0
            color: (ARCO_LIMIT_OK)
            uniform track: (ARCO_FILL)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                let radius = self.rect_size.y * 0.25;
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, radius);
                sdf.fill(self.track);
                if self.share > 0.0 {
                    let width = max(self.rect_size.x * self.share, self.rect_size.y);
                    sdf.box(0.0, 0.0, width, self.rect_size.y, radius);
                    sdf.fill(self.color);
                }
                return sdf.result;
            }
        }
    }

    // The connection of a computer: a filled dot, or a ring while it is offline.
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

/// Keeps the symbols of the live `SymbolSet` for [`symbol`]. The app holds one.
#[derive(Live, LiveRegister)]
pub struct SymbolSet {
    #[rust]
    names: usize,
}

impl LiveHook for SymbolSet {
    fn apply_value_unknown(
        &mut self,
        _: &mut Cx,
        _: &mut Apply,
        index: usize,
        nodes: &[LiveNode],
    ) -> usize {
        if let LiveValue::Dependency(_) = &nodes[index].value {
            self.names += 1;
            SYMBOLS.with_borrow_mut(|symbols| {
                symbols.insert(nodes[index].id, nodes[index].value.clone())
            });
        }
        nodes.skip_node(index)
    }
}

thread_local! {
    static SYMBOLS: std::cell::RefCell<std::collections::HashMap<LiveId, LiveValue>> = Default::default();
}

/// The file of a symbol of `SymbolSet`, for the `svg_file` of an icon.
pub fn symbol(name: LiveId) -> LiveValue {
    SYMBOLS.with_borrow(|symbols| symbols.get(&name).cloned().unwrap_or(LiveValue::None))
}

/// Shows the symbol `name` in `icon`, in `color`.
pub fn set_symbol(cx: &mut Cx, icon: &WidgetRef, name: LiveId, color: Vec4) {
    let file = symbol(name);
    icon.apply_over(
        cx,
        live! { draw_icon: { svg_file: (file), color: (color) } },
    );
}

// Colors set from Rust share the UI thread with Makepad's active palette.
thread_local! {
    static DARK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn is_dark() -> bool {
    DARK.get()
}

pub fn set_dark(dark: bool) {
    DARK.set(dark);
}

// The palette's roles for colors that Rust sets, by their light values. `dark_rgb` names the
// dark ones; both have to match `palette_light.rs` and `palette_dark.rs`.
pub const LABEL: u32 = 0x000000;
pub const TEXT2: u32 = 0x55555B;
pub const MUTED: u32 = 0x7C7C82;
pub const GRAY: u32 = 0x8E8E93;
pub const DISABLED: u32 = 0xC7C7CC;
pub const BORDER: u32 = 0xE5E5EA;
/// A plain page, such as a conversation.
pub const BG: u32 = 0xFFFFFF;
/// A card. The same white as [`BG`], one step apart so that the dark palette can tell them.
pub const SURFACE: u32 = 0xFFFFFE;
/// A grouped page.
pub const DESK: u32 = 0xF2F2F7;
/// A fill inside a card. The same grey as [`DESK`], one step apart like [`SURFACE`].
pub const SUBTLE: u32 = 0xF2F2F6;
pub const BLUE: u32 = 0x007AFF;
pub const BLUE_SOFT: u32 = 0xE5F1FF;
pub const GREEN: u32 = 0x34C759;
pub const GREEN_INK: u32 = 0x248A3D;
pub const GREEN_SOFT: u32 = 0xE4F8E9;
pub const ORANGE: u32 = 0xFF9500;
pub const ORANGE_INK: u32 = 0xC93400;
pub const ORANGE_SOFT: u32 = 0xFFF4E2;
pub const RED: u32 = 0xFF3B30;
pub const RED_INK: u32 = 0xD70015;
pub const RED_SOFT: u32 = 0xFFECEB;
pub const INDIGO: u32 = 0x5856D6;
pub const PURPLE: u32 = 0xAF52DE;
pub const TEAL: u32 = 0x30B0C7;

fn dark_rgb(hex: u32) -> u32 {
    match hex {
        LABEL => 0xFFFFFF,
        TEXT2 => 0xC7C7CC,
        MUTED => 0x98989F,
        DISABLED => 0x48484A,
        BORDER => 0x38383A,
        BG | DESK => 0x000000,
        SURFACE => 0x1C1C1E,
        SUBTLE => 0x2C2C2E,
        BLUE => 0x0A84FF,
        BLUE_SOFT => 0x0B2A4A,
        GREEN => 0x30D158,
        GREEN_INK => 0x30DB5B,
        GREEN_SOFT => 0x12301A,
        ORANGE => 0xFF9F0A,
        ORANGE_INK => 0xFFB340,
        ORANGE_SOFT => 0x33240A,
        RED => 0xFF453A,
        RED_INK => 0xFF6961,
        RED_SOFT => 0x3A1715,
        INDIGO => 0x5E5CE6,
        PURPLE => 0xBF5AF2,
        TEAL => 0x40C8E0,
        _ => hex,
    }
}

/// A color of the active palette as `0xRRGGBB`, under the scrim of a sheet when `covered`. The
/// share of black is that of `ARCO_SCRIM`.
pub fn page_color(role: u32, covered: bool) -> u32 {
    let hex = if is_dark() { dark_rgb(role) } else { role };
    under_scrim(hex, covered)
}

pub fn under_scrim(hex: u32, covered: bool) -> u32 {
    let light = match (covered, is_dark()) {
        (false, _) => 0xFF,
        (true, false) => 0xFF - 0x33,
        (true, true) => 0xFF - 0x7A,
    };
    [16, 8, 0].into_iter().fold(0, |out, shift| {
        out | (((hex >> shift) & 0xFF) * light / 0xFF) << shift
    })
}

/// The fill and the ink of the button that stops a turn.
pub fn stop_colors() -> (Vec4, Vec4) {
    if is_dark() {
        (fixed_color(0xFFFFFF, 1.0), fixed_color(0x000000, 1.0))
    } else {
        (fixed_color(0x1C1C1E, 1.0), fixed_color(0xFFFFFF, 1.0))
    }
}

/// An opaque color of the active palette from its role.
pub fn rgb(role: u32) -> Vec4 {
    rgba(role, 1.0)
}

/// A color of the active palette from its role, with an alpha.
pub fn rgba(role: u32, alpha: f32) -> Vec4 {
    let hex = if is_dark() { dark_rgb(role) } else { role };
    fixed_color(hex, alpha)
}

/// The same color in both palettes, such as an agent's own.
pub fn fixed_color(hex: u32, alpha: f32) -> Vec4 {
    let channel = |shift: u32| ((hex >> shift) & 0xFF) as f32 / 255.0;
    vec4(channel(16), channel(8), channel(0), alpha)
}

/// The tier colour of a plan limit's used share: below 70%, from 70% and from 90% used.
pub fn limit_tone(percent: u32) -> Vec4 {
    rgb(match percent {
        0..70 => BLUE,
        70..90 => ORANGE,
        _ => RED,
    })
}

/// The tier colour of a context share: below 50%, 80% and 95%, and beyond.
pub fn context_tone(percent: u32) -> Vec4 {
    rgb(match percent {
        0..50 => GREEN,
        50..80 => BLUE,
        80..95 => ORANGE,
        _ => RED,
    })
}

/// Makes a `GroupRow` the first or the last of its card, both, or one in the middle.
pub fn place_in_group(cx: &mut Cx, row: &WidgetRef, first: bool, last: bool) {
    let (first, last) = (f64::from(first), f64::from(last));
    crate::kit::swipe_row::surface(row)
        .apply_over(cx, live! { draw_bg: { first: (first), last: (last) } });
}

/// The name of an `EntryRow`, and under it where the entry is unless that is empty.
pub fn fill_entry(cx: &mut Cx, row: &WidgetRef, name: &str, place: &str) {
    set_label(cx, &row.label(ids!(name)), name);
    row.view(ids!(place_box)).set_visible(cx, !place.is_empty());
    set_label(cx, &row.label(ids!(place)), place);
}

/// Shows a `ChipButton` as the chosen one of its row, or as another.
pub fn choose_chip(cx: &mut Cx, chip: &ButtonRef, chosen: bool) {
    let ink = if chosen {
        fixed_color(0xFFFFFF, 1.0)
    } else {
        rgb(LABEL)
    };
    let amount = f64::from(chosen);
    chip.apply_over(
        cx,
        live! {
            draw_bg: { chosen: (amount) }
            draw_text: { color: (ink), color_hover: (ink), color_down: (ink), color_focus: (ink) }
        },
    );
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
    fn switching_restores_ink() {
        let light = rgb(LABEL);
        set_dark(true);
        let dark = rgb(LABEL);
        let bg = rgb(BG);
        let stop = stop_colors();
        set_dark(false);
        assert_eq!(light, rgb(LABEL));
        assert_eq!(dark, fixed_color(0xFFFFFF, 1.));
        assert_eq!(bg, fixed_color(0x000000, 1.));
        assert_eq!(stop.1, bg);
        assert!(stop.0.x > 0.9);
    }
}
