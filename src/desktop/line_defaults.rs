//! Only appearance is remembered. Labels, calibration, links and coordinates
//! always belong to the drawing in its own document.
use super::*;
use serde::{Deserialize, Serialize};

const FILE: &str = "line-defaults.json";
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Saved {
    route: Option<ann::Route>,
    double: bool,
    width: f32,
    opacity: f32,
    color: [f32; 3],
    stroke: StrokeStyle,
    endings: Option<ann::LineEndings>,
    options: ann::LineOptions,
}

impl Saved {
    fn capture(kind: &Kind, style: &Style) -> Self {
        let route = match kind {
            Kind::RoutedLine { route, .. }
            | Kind::RoutedArrow { route, .. }
            | Kind::RoutedDoubleArrow { route, .. } => Some(*route),
            _ => None,
        };
        Self {
            route,
            double: matches!(
                kind,
                Kind::DoubleLine { .. } | Kind::DoubleArrow { .. } | Kind::RoutedDoubleArrow { .. }
            ),
            width: style.width,
            opacity: style.opacity,
            color: style.color,
            stroke: style.stroke,
            endings: style.line_endings,
            options: style.line_options(),
        }
    }
    fn restore(&self, style: &mut Style, same: bool) {
        style.color = self.color;
        style.width = self.width;
        style.opacity = self.opacity;
        style.stroke = self.stroke;
        style.line_endings = if same { self.endings } else { None };
        style.set_line_options(if same {
            self.options
        } else {
            ann::LineOptions {
                spacing: self.options.spacing,
                amplitude: self.options.amplitude,
                ..Default::default()
            }
        });
    }
    fn valid(&self) -> bool {
        let mut style = Style::default();
        self.restore(&mut style, true);
        Annotation::new(
            0,
            [0., 0., 120., 80.],
            Kind::Line {
                start: [0., 0.],
                end: [1., 1.],
                arrow: true,
            },
            style,
        )
        .validate()
        .is_ok()
    }
}

type Settings = [Option<Saved>; 2];
pub(super) struct State {
    root: PathBuf,
    current: Settings,
    dirty: bool,
    pub(super) error: Option<String>,
}
impl State {
    pub(super) fn load(root: PathBuf) -> Self {
        match preferences::load::<Settings>(&root, FILE).and_then(|data| {
            anyhow::ensure!(
                data.iter().flatten().all(Saved::valid),
                "Invalid line preferences"
            );
            Ok(data)
        }) {
            Ok(current) => Self {
                root,
                current,
                dirty: false,
                error: None,
            },
            Err(e) => Self {
                root,
                current: Default::default(),
                dirty: false,
                error: Some(format!("Could not read line preferences: {e:#}")),
            },
        }
    }
    pub(super) fn stroke(&self) -> StrokeStyle {
        self.current[0]
            .as_ref()
            .map_or(StrokeStyle::Solid, |s| s.stroke)
    }
    pub(super) fn remember(&mut self, kind: &Kind, style: &Style) {
        if ann::line_endings(kind, style).is_none() {
            return;
        }
        let arrow = matches!(
            kind,
            Kind::Line { arrow: true, .. }
                | Kind::DoubleArrow { .. }
                | Kind::RoutedDoubleArrow { .. }
                | Kind::RoutedArrow { .. }
        );
        let slot = &mut self.current[usize::from(arrow)];
        let value = Saved::capture(kind, style);
        if slot.as_ref() != Some(&value) && value.valid() {
            *slot = Some(value);
            self.dirty = true;
        }
    }
    pub(super) fn flush(&mut self) -> Option<String> {
        if !self.dirty || self.error.is_some() {
            return None;
        }
        self.dirty = false;
        self.error = preferences::save(&self.root, FILE, &self.current)
            .err()
            .map(|e| format!("Could not save line preferences: {e:#}"));
        self.error.clone()
    }
    pub(super) fn restore(&self, tool: Tool, style: &mut Style) {
        style.line_endings = None;
        style.line_options = None;
        if !(tool.is_line() || tool.is_arrow()) {
            return;
        }
        if let Some(saved) = &self.current[usize::from(tool.is_arrow())] {
            let double = matches!(
                tool,
                Tool::DoubleLine
                    | Tool::DoubleArrow
                    | Tool::DoubleCurvedArrow
                    | Tool::DoubleElbowArrow
                    | Tool::DoubleSteppedArrow
            );
            saved.restore(style, tool.route() == saved.route && double == saved.double);
        } else {
            style.stroke = StrokeStyle::Solid;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn line_and_arrow_appearance_survive_relaunch_independently() {
        let root = tempfile::tempdir().unwrap();
        let mut state = State::load(root.path().into());
        let mut style = Style {
            width: 3.,
            stroke: StrokeStyle::CrossTicks,
            ..Default::default()
        };
        style.set_line_options(ann::LineOptions {
            spacing: Some(12.),
            ..Default::default()
        });
        state.remember(&drawing_properties::tool_kind(Tool::Line).unwrap(), &style);
        let line = style.clone();
        style.color = [0.8, 0.1, 0.5];
        style.stroke = StrokeStyle::ShortDash;
        style.line_endings = Some(ann::LineEndings::dimension(true, 12.));
        state.remember(&drawing_properties::tool_kind(Tool::Arrow).unwrap(), &style);
        let arrow = style.clone();
        assert_eq!(state.flush(), None);
        let reloaded = State::load(root.path().into());
        reloaded.restore(Tool::Line, &mut style);
        assert_eq!(style, line);
        reloaded.restore(Tool::Arrow, &mut style);
        assert_eq!(style, arrow);
        reloaded.restore(Tool::Rectangle, &mut style);
        assert_eq!(style.line_options, None);
        assert_eq!(style.line_endings, None);
    }
}
