use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    pub(crate) fn is_valid(self) -> bool {
        (1..=8192).contains(&self.width) && (1..=8192).contains(&self.height)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum OutputView {
    Browser = 0,
    Stream = 1,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SizeEdit {
    Resize(OutputView, Size),
    SyncHere(OutputView),
}

#[cfg(test)]
#[path = "output_geometry_tests.rs"]
mod tests;
