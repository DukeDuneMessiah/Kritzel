//! Invertible changes to a page's element list.
use crate::model::Element;

pub enum ElementEdit {
    Replace(Vec<Element>),
    RemoveSuffix(usize),
    Append(Vec<Element>),
}

impl ElementEdit {
    /// Applies the change and returns its inverse step.
    pub fn apply(self, elements: &mut Vec<Element>) -> Self {
        match self {
            Self::Replace(before) => Self::Replace(std::mem::replace(elements, before)),
            Self::RemoveSuffix(len) => Self::Append(elements.split_off(len)),
            Self::Append(suffix) => {
                let len = elements.len();
                elements.extend(suffix);
                Self::RemoveSuffix(len)
            }
        }
    }
}
