//! Finds controls by the text a person sees. Everything drawn beneath an open
//! dialog is ignored, and scrolled content counts only where it is visible.
use iced::{
    Point, Rectangle, Vector,
    advanced::widget::{
        Id, Operation,
        operation::{Scrollable, TextInput},
    },
};
use serde::{Deserialize, Serialize};

/// Farthest distance between a field and its label.
const LABEL_GAP: f32 = 40.;

/// Where to point: visible text, one of several equal texts, or a position.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Target {
    Text(String),
    Nth { text: String, nth: usize },
    At { at: [f32; 2] },
}

#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub text: String,
    pub input: bool,
    #[serde(skip)]
    area: Rectangle,
    /// Center of the visible part, if any.
    pub at: Option<[i32; 2]>,
}

impl Item {
    fn point(&self) -> Option<Point> {
        self.at.map(|[x, y]| Point::new(x as f32, y as f32))
    }
}

pub(super) struct Page {
    pub(super) items: Vec<Item>,
    clip: Rectangle,
    offset: Vector,
    entering: Option<(Rectangle, Vector)>,
}

impl Page {
    pub(super) fn new(window: Rectangle) -> Self {
        Self {
            items: vec![],
            clip: window,
            offset: Vector::ZERO,
            entering: None,
        }
    }

    fn push(&mut self, bounds: Rectangle, text: &str, input: bool) {
        let area = bounds - self.offset;
        let at = self
            .clip
            .intersection(&area)
            .map(|r| [r.center_x() as i32, r.center_y() as i32]);
        self.items.push(Item {
            text: text.to_owned(),
            input,
            area,
            at,
        });
    }

    fn matching(&self, text: &str) -> Vec<&Item> {
        let lower = text.to_lowercase();
        let rules: [&dyn Fn(&str) -> bool; 3] =
            [&|s| s == text, &|s| s.to_lowercase() == lower, &|s| {
                s.to_lowercase().contains(&lower)
            }];
        rules
            .iter()
            .map(|rule| {
                self.items
                    .iter()
                    .filter(|i| rule(i.text.trim()))
                    .collect::<Vec<_>>()
            })
            .find(|found| !found.is_empty())
            .unwrap_or_default()
    }

    pub(super) fn shows(&self, text: &str) -> bool {
        self.matching(text).iter().any(|i| i.at.is_some())
    }

    fn one(&self, text: &str, nth: Option<usize>) -> Result<&Item, String> {
        let all = self.matching(text);
        let shown: Vec<_> = all.iter().copied().filter(|i| i.at.is_some()).collect();
        match (shown.as_slice(), nth) {
            ([], _) if all.is_empty() => Err(format!("\"{text}\" is not on the page")),
            ([], _) => Err(format!("\"{text}\" is scrolled out of view")),
            ([item], None) => Ok(item),
            (many, Some(n)) => n
                .checked_sub(1)
                .and_then(|i| many.get(i).copied())
                .ok_or_else(|| format!("\"{text}\" is shown {} times, not {n}", many.len())),
            (many, None) => Err(format!(
                "\"{text}\" is shown {} times at {:?}, add \"nth\"",
                many.len(),
                many.iter().filter_map(|i| i.at).collect::<Vec<_>>()
            )),
        }
    }

    pub(super) fn point(&self, target: &Target) -> Result<Point, String> {
        let item = match target {
            Target::At { at: [x, y] } => return Ok(Point::new(*x, *y)),
            Target::Text(text) => self.one(text, None)?,
            Target::Nth { text, nth } => self.one(text, Some(*nth))?,
        };
        item.point().ok_or_else(|| "nothing visible here".into())
    }

    /// A field is named by the label above or before it, or by its own text.
    pub(super) fn field(&self, target: &Target) -> Result<Point, String> {
        let label = match target {
            Target::At { .. } => return self.point(target),
            Target::Text(text) => self.one(text, None)?,
            Target::Nth { text, nth } => self.one(text, Some(*nth))?,
        };
        if label.input {
            return self.point(target);
        }
        self.items
            .iter()
            .filter(|i| i.input)
            .filter_map(|i| Some((gap(label.area, i.area)?, i.point()?)))
            .min_by(|(a, _), (b, _)| a.total_cmp(b))
            .map(|(_, point)| point)
            .ok_or_else(|| format!("no text field belongs to \"{}\"", label.text))
    }

    pub(super) fn is_field(&self, point: Point) -> bool {
        self.items.iter().any(|i| i.input && i.area.contains(point))
    }
}

fn gap(label: Rectangle, field: Rectangle) -> Option<f32> {
    let below = field.y - (label.y + label.height);
    let after = field.x - (label.x + label.width);
    let same_column = label.x < field.x + field.width && field.x < label.x + label.width;
    let same_row = (field.y..field.y + field.height).contains(&label.center_y());
    let gap = if same_column && below > -1. {
        below
    } else if same_row && after > -1. {
        after
    } else {
        return None;
    };
    (gap <= LABEL_GAP).then_some(gap)
}

impl Operation for Page {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let outer = (self.clip, self.offset);
        if let Some((bounds, translation)) = self.entering.take() {
            self.clip = self
                .clip
                .intersection(&(bounds - self.offset))
                .unwrap_or_default();
            self.offset += translation;
        }
        operate(self);
        (self.clip, self.offset) = outer;
    }
    fn container(&mut self, id: Option<&Id>, _bounds: Rectangle) {
        if id == Some(&Id::new(crate::ui::DIALOG)) {
            self.items.clear();
        }
    }
    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        _content: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.entering = Some((bounds, translation));
    }
    fn text_input(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn TextInput) {
        self.push(bounds, state.text(), true);
    }
    fn text(&mut self, _id: Option<&Id>, bounds: Rectangle, text: &str) {
        self.push(bounds, text, false);
    }
}
