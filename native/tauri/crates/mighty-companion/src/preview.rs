//! The read-only companion panel. Never pass raw prompts, identifiers or paths to the display list.
//! A task click is an index into the same keyed view that was drawn. The host validates it again before navigating.

use mighty_platform::pet::PetBitmap;

pub const CLOSE: &str = "panel-close";
pub const BACK: &str = "preview-back";
pub const TASKS: &str = "preview-tasks";
pub const MODELS: &str = "preview-models";
pub const RESULTS: &str = "preview-results";
pub const NEXT: &str = "preview-next";
pub const PREVIOUS: &str = "preview-previous";
pub const ZOOM: &str = "preview-zoom";
pub const OPEN: &str = "preview-open";
pub const TASK: &str = "preview-task-";
pub const WIDTH: f64 = 344.0;
pub const ZOOM_WIDTH: f64 = 512.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Page {
    #[default]
    Summary,
    Tasks,
    Usage,
    Results {
        index: usize,
        zoom: bool,
    },
}

impl Page {
    pub fn next(self, action: &str, result_count: usize) -> Option<Self> {
        use Page::*;
        match (self, action) {
            (Summary, TASKS) => Some(Tasks),
            (Summary, MODELS) => Some(Usage),
            (Summary, RESULTS) if result_count > 0 => Some(Results { index: 0, zoom: false }),
            (Results { index, zoom }, ZOOM) if index < result_count => Some(Results { index, zoom: !zoom }),
            (Results { index, zoom: true }, BACK) => Some(Results { index, zoom: false }),
            (Results { index, .. }, NEXT | PREVIOUS) if index < result_count && result_count > 1 => {
                let next = if action == NEXT { index + 1 } else { index + result_count - 1 };
                Some(Results { index: next % result_count, zoom: false })
            }
            (_, BACK) => Some(Summary),
            _ => None,
        }
    }
}

/// All words are prepared by the host in the proper locale. The numeric quota is the percentage *used*.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quota {
    pub title: String,
    pub detail: String,
    pub used: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    pub title: String,
    pub detail: String,
    pub waiting: bool,
    pub opens: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Preview {
    pub page: Page,
    pub connected: String,
    pub checked: String,
    pub available: bool,
    pub tasks: Vec<Activity>,
    pub tokens: String,
    pub models: Vec<(String, String)>,
    pub separate: Vec<(String, String)>,
    pub quotas: Vec<Quota>,
    pub quota_note: String,
    pub note: String,
    pub result_note: String,
    pub results: Vec<String>,
    pub picture: Option<PetBitmap>,
}

impl Preview {
    pub fn zoomed(&self) -> bool {
        matches!(self.page, Page::Results { zoom: true, .. })
    }

    pub fn width(&self) -> f64 {
        if self.zoomed() { ZOOM_WIDTH } else { WIDTH }
    }
}
