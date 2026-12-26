//! Bounded messages passed to the native typesetting child. It never receives
//! workspace paths. Images are staged as numbered, read-only inputs by the parent.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize, Default, Eq, PartialEq, Hash)]
pub enum GraphicKind {
    #[default]
    Formula,
    Diagram,
    Svg,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default, Eq, PartialEq, Hash)]
pub struct Graphic {
    pub kind: GraphicKind,
    pub value: String,
    pub dark: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Paper {
    pub letter: bool,
    pub landscape: bool,
    pub margins: [u8; 4],
    pub numbers: bool,
}
impl Default for Paper {
    fn default() -> Self {
        Self {
            letter: false,
            landscape: false,
            margins: [15; 4],
            numbers: false,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Request {
    Graphics(Vec<Graphic>),
    Export {
        markdown: String,
        paper: Paper,
        images: BTreeMap<String, usize>,
        preview: bool,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Response {
    pub pages: usize,
    pub errors: BTreeMap<usize, String>,
    pub warnings: Vec<String>,
    pub error: Option<String>,
}
