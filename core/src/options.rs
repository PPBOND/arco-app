//! The options a composer gives their own controls: the model, the reasoning effort and the
//! access mode, found by the category the agent reports. Every other option stays reachable from
//! the model sheet. Choice names are shown as the host sends them; only their layout changes.

use arco_proto::{ConfigCategory, ConfigChoice, ConfigOption};

/// The options of one conversation by role. Each role takes the first option of its category
/// that offers choices; the rest, such as Codex's further access settings or a speed tier, are
/// in `other` in the agent's order.
#[derive(Debug, Default)]
pub struct Roles<'a> {
    pub model: Option<&'a ConfigOption>,
    pub effort: Option<&'a ConfigOption>,
    /// The access setting next to the attachments: the first mode option that can relax
    /// safeguards, otherwise the first mode option.
    pub mode: Option<&'a ConfigOption>,
    pub other: Vec<&'a ConfigOption>,
}

pub fn roles(options: &[ConfigOption]) -> Roles<'_> {
    let offered = || options.iter().filter(|option| !option.choices.is_empty());
    let first = |category: ConfigCategory| offered().find(|option| option.category == category);
    let model = first(ConfigCategory::Model);
    let effort = first(ConfigCategory::ThoughtLevel);
    let mode = offered()
        .filter(|option| option.category == ConfigCategory::Mode)
        .find(|option| option.choices.iter().any(|choice| choice.danger))
        .or_else(|| first(ConfigCategory::Mode));
    let taken = [model, effort, mode];
    let other = offered()
        .filter(|option| !taken.iter().flatten().any(|role| role.id == option.id))
        .collect();
    Roles {
        model,
        effort,
        mode,
        other,
    }
}

/// The choice the option is set to, if the agent lists it.
pub fn chosen(option: &ConfigOption) -> Option<&ConfigChoice> {
    option
        .choices
        .iter()
        .find(|choice| choice.value == option.current_value)
}

/// The name of the current value, or the raw value when the agent lists no such choice.
pub fn current_name(option: &ConfigOption) -> &str {
    value_name(option, &option.current_value)
}

/// The name of one value, or the raw value when the agent lists no such choice.
pub fn value_name<'a>(option: &'a ConfigOption, value: &'a str) -> &'a str {
    option
        .choices
        .iter()
        .find(|choice| choice.value == value)
        .map_or(value, |choice| choice.name.as_str())
}


/// The user can choose between models.
pub fn has_models(options: &[ConfigOption]) -> bool {
    options
        .iter()
        .any(|option| option.category == ConfigCategory::Model && !option.choices.is_empty())
}

/// The choice that stands for the model of a conversation. Pi's history names a model without its
/// provider, which its options put in front: "claude/opus" is "magpie/claude/opus". When two
/// providers have that model, either can be meant.
fn choice_of_model<'a>(option: &'a ConfigOption, model: &str) -> Option<&'a str> {
    let values = || option.choices.iter().map(|choice| choice.value.as_str());
    let behind_provider = |value: &&str| {
        value
            .strip_suffix(model)
            .is_some_and(|provider| provider.ends_with('/'))
    };
    values().find(|value| *value == model).or_else(|| {
        let mut found = values().filter(behind_provider);
        found.next().filter(|_| found.next().is_none())
    })
}

/// What an agent offers to a conversation that does not run, next to the options `own` that are
/// known of it. `answer` has the values of a new conversation. None of them counts as set here:
/// only `model`, which the conversation last used, is shown as chosen.
pub fn offered(
    own: Vec<ConfigOption>,
    answer: Vec<ConfigOption>,
    model: Option<&str>,
) -> Vec<ConfigOption> {
    let used = answer
        .iter()
        .find(|option| option.category == ConfigCategory::Model)
        .and_then(|option| Some((option, choice_of_model(option, model?)?)));
    let same_model = used.is_some_and(|(option, value)| option.current_value == value);
    let model = used.map(|(_, value)| value.to_owned()).or(model.map(str::to_owned));
    let only_models = !own.is_empty();
    let mut options = own;
    options.retain(|option| option.category != ConfigCategory::Model);
    for mut option in answer {
        let fits = match option.category {
            ConfigCategory::Model => true,
            ConfigCategory::Mode => !only_models,
            // Thinking levels and the like belong to the model they were reported for.
            _ => !only_models && same_model,
        };
        if !fits || option.choices.is_empty() {
            continue;
        }
        option.current_value = match option.category {
            ConfigCategory::Model => model.clone().unwrap_or_default(),
            _ => String::new(),
        };
        options.push(option);
    }
    options
}

/// The current value relaxes the agent's safeguards.
pub fn is_danger(option: &ConfigOption) -> bool {
    chosen(option).is_some_and(|choice| choice.danger)
}

/// A model name and the qualifier after it: "Opus 4.5 (1M context)" is "Opus 4.5" with
/// "1M context", and "gpt-x · Manual" is "gpt-x" with "Manual".
pub fn split_model_name(name: &str) -> (&str, Option<&str>) {
    let name = name.trim();
    if let Some(inner) = name.strip_suffix(')')
        && let Some(open) = inner.rfind(" (")
    {
        let (head, qualifier) = (inner[..open].trim(), inner[open + 2..].trim());
        if !head.is_empty() && !qualifier.is_empty() {
            return (head, Some(qualifier));
        }
    }
    if let Some((head, qualifier)) = name.split_once(" · ")
        && !head.trim().is_empty()
        && !qualifier.trim().is_empty()
    {
        return (head.trim(), Some(qualifier.trim()));
    }
    (name, None)
}

/// The models the sheet lists before "More models": the agent's first `count`, with the chosen
/// one always among them, and how many more the full list holds.
pub fn shown_models(option: &ConfigOption, count: usize) -> (Vec<&ConfigChoice>, usize) {
    let mut shown: Vec<&ConfigChoice> = option.choices.iter().take(count).collect();
    if let Some(current) = chosen(option)
        && count > 0
        && !shown.iter().any(|choice| choice.value == current.value)
    {
        shown.pop();
        shown.push(current);
    }
    let more = option.choices.len() - shown.len();
    (shown, more)
}

/// One stop of the reasoning-effort control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffortStop<'a> {
    pub value: &'a str,
    pub label: String,
    /// The agent's "default" choice, which leaves the level to the agent.
    pub default: bool,
}

/// The stops of an effort option: the agent's default choice first when it offers one, then
/// the levels in the agent's order. A level named only by its ID (`low`) starts with a capital,
/// a repeated option name in front of a level ("Effort: High") goes, and "Default (High)" reads
/// "Default", since the agent may pick another level later.
pub fn effort_stops(option: &ConfigOption) -> Vec<EffortStop<'_>> {
    let (defaults, levels): (Vec<_>, Vec<_>) =
        option.choices.iter().partition(|choice| is_default(choice));
    defaults
        .into_iter()
        .chain(levels)
        .map(|choice| EffortStop {
            value: &choice.value,
            label: effort_label_of(option, choice),
            default: is_default(choice),
        })
        .collect()
}

/// What the model pill adds after the model: the chosen effort level, or nothing while the
/// agent's default applies.
pub fn effort_label(option: &ConfigOption) -> Option<String> {
    let choice = chosen(option)?;
    (!is_default(choice)).then(|| effort_label_of(option, choice))
}

fn is_default(choice: &ConfigChoice) -> bool {
    let value = choice.value.to_ascii_lowercase();
    value == "default" || value == "auto"
}

fn effort_label_of(option: &ConfigOption, choice: &ConfigChoice) -> String {
    let mut name = choice.name.trim();
    if is_default(choice)
        && let Some(open) = name.find(" (")
        && name.ends_with(')')
        && open > 0
    {
        name = &name[..open];
    }
    let heading = option.name.trim();
    if !heading.is_empty()
        && let Some(rest) = name.strip_prefix(heading)
    {
        let rest = rest.trim_start_matches([':', '-', '·', ' ']);
        if !rest.is_empty() {
            name = rest;
        }
    }
    if name.is_empty() {
        name = &choice.value;
    }
    let id_like = name
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte == b'-' || byte == b'_');
    let mut label = name.to_owned();
    if id_like && let Some(first) = label.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    label
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(value: &str, name: &str) -> ConfigChoice {
        ConfigChoice {
            value: value.into(),
            name: name.into(),
            description: None,
            group: None,
            danger: false,
        }
    }

    fn option(id: &str, name: &str, category: ConfigCategory, current: &str) -> ConfigOption {
        ConfigOption {
            id: id.into(),
            name: name.into(),
            description: None,
            category,
            current_value: current.into(),
            choices: Vec::new(),
        }
    }

    #[test]
    fn a_stored_model_is_found_behind_its_provider() {
        let offer = |values: &[&str], current: &str| {
            let mut model = option("model", "Model", ConfigCategory::Model, current);
            model.choices = values.iter().map(|value| choice(value, value)).collect();
            let mut level = option("level", "Level", ConfigCategory::ThoughtLevel, "high");
            level.choices = vec![choice("low", "Low"), choice("high", "High")];
            vec![model, level]
        };
        let shown = |answer: &Vec<ConfigOption>, model| -> Vec<String> {
            let options = offered(Vec::new(), answer.clone(), model).into_iter();
            options.map(|option| option.current_value).collect()
        };
        // Its thinking levels come along, with none of them marked. Those of another model do not.
        let one = offer(&["m/claude/opus", "m/claude/sonnet"], "m/claude/opus");
        assert_eq!(shown(&one, Some("claude/opus")), ["m/claude/opus", ""]);
        assert_eq!(shown(&one, Some("claude/sonnet")), ["m/claude/sonnet"]);
        assert_eq!(shown(&one, Some("pus")), ["pus"]);
        assert_eq!(shown(&one, None), [""]);
        // Two providers have it.
        let two = offer(&["m/claude/opus", "n/claude/opus"], "m/claude/opus");
        assert_eq!(shown(&two, Some("claude/opus")), ["claude/opus"]);
        assert_eq!(shown(&two, Some("n/claude/opus")), ["n/claude/opus"]);
    }

    #[test]
    fn roles_take_the_first_option_of_each_category_and_keep_the_rest() {
        let mut model = option("model", "Model", ConfigCategory::Model, "a");
        model.choices = vec![choice("a", "A")];
        let mut effort = option(
            "effort",
            "Reasoning effort",
            ConfigCategory::ThoughtLevel,
            "low",
        );
        effort.choices = vec![choice("low", "low")];
        let mut collaboration = option("mode", "Collaboration mode", ConfigCategory::Mode, "d");
        collaboration.choices = vec![choice("d", "Default")];
        let mut sandbox = option("permissions", "Sandbox profile", ConfigCategory::Mode, "w");
        sandbox.choices = vec![choice("w", "Workspace"), {
            let mut full = choice("f", "Full access");
            full.danger = true;
            full
        }];
        let mut speed = option("serviceTier", "Speed", ConfigCategory::Other, "s");
        speed.choices = vec![choice("s", "Standard")];
        let empty = option("empty", "Nothing to pick", ConfigCategory::Other, "x");
        let options = [model, effort, collaboration, sandbox, speed, empty];
        let roles = roles(&options);
        assert_eq!(roles.model.unwrap().id, "model");
        assert_eq!(roles.effort.unwrap().id, "effort");
        // The mode that can relax safeguards wins the composer's place.
        assert_eq!(roles.mode.unwrap().id, "permissions");
        let other: Vec<_> = roles
            .other
            .iter()
            .map(|option| option.id.as_str())
            .collect();
        assert_eq!(other, ["mode", "serviceTier"]);
        assert!(roles.mode.is_some_and(|mode| !is_danger(mode)));
    }

    #[test]
    fn effort_stops_put_the_default_first_and_read_cleanly() {
        let mut effort = option("effort", "Effort", ConfigCategory::ThoughtLevel, "default");
        effort.choices = vec![
            choice("low", "low"),
            choice("default", "Default (High)"),
            choice("high", "Effort: High"),
            choice("xhigh", "xhigh"),
        ];
        let stops = effort_stops(&effort);
        let labels: Vec<_> = stops.iter().map(|stop| stop.label.as_str()).collect();
        assert_eq!(labels, ["Default", "Low", "High", "Xhigh"]);
        assert!(stops[0].default && !stops[1].default);
        assert_eq!(stops[2].value, "high");
        // The default level adds nothing to the model pill; a chosen level does.
        assert_eq!(effort_label(&effort), None);
        effort.current_value = "low".into();
        assert_eq!(effort_label(&effort).as_deref(), Some("Low"));
        effort.current_value = "unknown".into();
        assert_eq!(effort_label(&effort), None);
    }

    #[test]
    fn the_chosen_model_is_always_among_the_first_ones() {
        let mut model = option("model", "Model", ConfigCategory::Model, "e");
        model.choices = ["a", "b", "c", "d", "e", "f"]
            .into_iter()
            .map(|value| choice(value, value))
            .collect();
        let (shown, more) = shown_models(&model, 4);
        let shown: Vec<_> = shown.iter().map(|choice| choice.value.as_str()).collect();
        assert_eq!((shown, more), (vec!["a", "b", "c", "e"], 2));
        model.current_value = "b".into();
        let (shown, more) = shown_models(&model, 4);
        assert_eq!((shown.len(), more), (4, 2));
        let (shown, more) = shown_models(&model, 10);
        assert_eq!((shown.len(), more), (6, 0));
    }

    #[test]
    fn model_names_split_off_their_qualifier() {
        assert_eq!(
            split_model_name("Opus 4.5 (1M context)"),
            ("Opus 4.5", Some("1M context"))
        );
        assert_eq!(
            split_model_name("gpt-x · Manual"),
            ("gpt-x", Some("Manual"))
        );
        assert_eq!(split_model_name(" Sonnet "), ("Sonnet", None));
        assert_eq!(split_model_name("(odd)"), ("(odd)", None));
    }
}
