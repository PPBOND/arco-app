//! Which labels fit beside the buttons in the composer's control row. The buttons and the permission
//! icon always keep their room; the access mode and the effort show whole or not at all.

use crate::text::{self, columns_of};

// Fixed widths in the control row. The spacer is a fourth child of
// the bar, with a gap on each side. The trailing buttons have no margins.
const CARD_PADDING: f64 = 24.;
const PLUS_WIDTH: f64 = 40.;
const ACTION_WIDTH: f64 = 44.;
const MODE_WIDTH: f64 = 40.;
const MODEL_CHROME: f64 = 38.; // 22 padding, 12 chevron, 4 gap
const BAR_GAP: f64 = 4.;

/// What the access mode and model capsules say, before fitting them to the row.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Capsules {
    pub(super) mode: Option<(String, bool)>,
    pub(super) model: Option<(String, Option<String>)>,
    pub(super) plus: bool,
    pub(super) stop: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Role {
    Mode,
    Model,
    Effort,
}

#[derive(Default, Debug)]
pub(super) struct Labels {
    pub(super) mode: String,
    pub(super) model: String,
    pub(super) effort: String,
}

/// Fit the actual font advances. Always reserve both actions and the permission
/// icon. Keep settings readable as whole labels and ellipsize only the model.
pub(super) fn fit_labels(
    width: f64,
    c: &Capsules,
    mut measure: impl FnMut(Role, &str) -> f64,
) -> Labels {
    let mut room = width - CARD_PADDING - ACTION_WIDTH - 2.; // pixel rounding
    if c.stop {
        room -= ACTION_WIDTH;
    }
    if c.plus {
        room -= PLUS_WIDTH + BAR_GAP;
    }
    if c.mode.is_some() {
        room -= MODE_WIDTH + BAR_GAP;
    }
    let mut labels = Labels::default();
    if let Some((name, effort)) = &c.model {
        room -= MODEL_CHROME + BAR_GAP;
        let model = text::one_line(name, 64);
        let full = measure(Role::Model, &model);
        if let Some(level) = effort.as_deref().and_then(control_label) {
            let cost = 5. + measure(Role::Effort, &level);
            if room - cost >= full.min(76.) {
                labels.effort = level;
                room -= cost;
            }
        }
        if full <= room {
            labels.model = model;
            room -= full;
        } else {
            // Bound the search even for a host-supplied name of arbitrary length.
            let mut lo = 0;
            let mut hi = columns_of(&model);
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                let candidate = text::one_line(&model, mid);
                if measure(Role::Model, &candidate) <= room {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            labels.model = text::one_line(&model, lo);
            return labels;
        }
    }
    if let Some((mode, _)) = &c.mode
        && let Some(label) = control_label(mode)
        && measure(Role::Mode, &label) + BAR_GAP <= room
    {
        labels.mode = label;
    }
    labels
}

// A host label may contain line breaks. Use the very same single line for
// measurement and display, without truncating a permission or effort level.
fn control_label(raw: &str) -> Option<String> {
    let mut result = String::new();
    let mut columns = 0;
    for word in raw.split_whitespace() {
        if !result.is_empty() {
            columns += 1;
            result.push(' ');
        }
        for ch in word.chars() {
            columns += if ch.is_ascii() { 1 } else { 2 };
            if columns > 16 {
                return None;
            }
            result.push(ch);
        }
    }
    (!result.is_empty()).then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The row is 8 units narrower than the phone.

    #[test]
    fn running_composer_reserves_both_actions_in_both_languages() {
        let measure = |_: Role, s: &str| columns_of(s) as f64 * 7.;
        for (mode, level) in [("完全访问", "高"), ("Full access", "High")] {
            let mut controls = Capsules {
                mode: Some((mode.into(), true)),
                model: Some(("GPT-6.3-Astra".into(), Some(level.into()))),
                plus: true,
                stop: true,
            };
            let running = fit_labels(376., &controls, measure);
            assert_eq!(running.model, "GPT-6.3-Astra");
            assert_eq!(running.effort, level);
            assert!(running.mode.is_empty());
            let narrow = fit_labels(296., &controls, measure);
            assert!(!narrow.model.is_empty());
            assert!(narrow.effort.is_empty());
            controls.stop = false;
            let wide = fit_labels(420., &controls, measure);
            assert_eq!(wide.mode, mode);
            assert_eq!(wide.effort, level);
            assert_eq!(wide.model, "GPT-6.3-Astra");
        }
    }

    #[test]
    fn host_labels_are_measured_as_the_same_single_line_we_display() {
        let controls = Capsules {
            mode: Some(("完全\n访问".into(), true)),
            model: Some(("A\r\nB".into(), Some("A\nB\tC\nD".into()))),
            ..Default::default()
        };
        let labels = fit_labels(380., &controls, |_, s| {
            assert!(!s.contains(['\n', '\r', '\t']));
            columns_of(s) as f64 * 7.
        });
        assert_eq!(labels.mode, "完全 访问");
        assert_eq!(labels.model, "A B");
        assert_eq!(labels.effort, "A B C D");
        assert!(control_label("  \n").is_none());
        assert!(control_label("A very long permission name").is_none());
    }

    #[test]
    fn compact_controls_show_a_complete_effort_or_just_the_model() {
        let controls = Capsules {
            mode: Some(("完全访问".into(), true)),
            model: Some(("GPT-6.3-Astra".into(), Some("中等".into()))),
            plus: true,
            stop: false,
        };
        let measure = |_: Role, text: &str| columns_of(text) as f64 * 6.5;
        let labels = fit_labels(376., &controls, measure);
        assert_eq!(labels.mode, "完全访问");
        assert_eq!(labels.model, "GPT-6.3-Astra");
        assert_eq!(labels.effort, "中等");
        // Rounded advances for the bundled bold model name and two Han glyphs.
        let labels = fit_labels(324., &controls, |role, _| match role {
            Role::Model => 90.,
            Role::Effort => 27.,
            Role::Mode => 54.,
        });
        assert!(labels.mode.is_empty());
        assert_eq!(labels.effort, "中等");
        assert_eq!(labels.model, "GPT-6.3-Astra");
    }

    #[test]
    fn a_wide_model_never_pushes_the_stop_button_offscreen() {
        let controls = Capsules {
            mode: Some(("Workspace write".into(), false)),
            model: Some(("W".repeat(500), Some("Medium".into()))),
            plus: true,
            stop: true,
        };
        let measure = |_: Role, s: &str| s.chars().count() as f64 * 13.;
        for width in [296., 334., 366., 386.] {
            let fit = fit_labels(width, &controls, measure);
            assert!(fit.model.ends_with('…'), "{fit:?}");
            assert!(fit.mode.is_empty());
            let effort = if fit.effort.is_empty() {
                0.
            } else {
                5. + measure(Role::Effort, &fit.effort)
            };
            assert!(measure(Role::Model, &fit.model) + effort + 244. <= width);
        }
    }
}
