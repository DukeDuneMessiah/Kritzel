//! Invertible changes to a page's element list.
use crate::model::Element;

pub enum ElementEdit {
    Replace(Vec<Element>),
    /// Swap the most recent stroke with its recognized form without copying a whole page.
    SwapLast(Box<Element>),
    RemoveSuffix(usize),
    Append(Vec<Element>),
}

impl ElementEdit {
    /// Applies the change and returns its inverse step.
    pub fn apply(self, elements: &mut Vec<Element>) -> Self {
        match self {
            Self::SwapLast(mut other) => {
                if let Some(last) = elements.last_mut() {
                    std::mem::swap(last, &mut *other);
                }
                Self::SwapLast(other)
            }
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
