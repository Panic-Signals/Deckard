//! Published rows share their immutable catalog storage across filter edits and views.
use crate::{Item, Results};
use std::sync::Arc;

pub type BrowserResults = Results<BrowserRows>;

#[derive(Clone, Default)]
pub struct BrowserRows {
    items: Arc<[Arc<Item>]>,
    order: Arc<[usize]>,
}

impl BrowserRows {
    pub(super) fn new(items: Arc<[Arc<Item>]>, order: Arc<[usize]>) -> Self {
        Self { items, order }
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    pub fn get(&self, at: usize) -> Option<&Item> {
        self.order.get(at).map(|id| self.items[*id].as_ref())
    }

    pub fn iter(&self) -> BrowserRowsIter<'_> {
        BrowserRowsIter { items: &self.items, order: self.order.iter() }
    }

    pub fn first(&self) -> Option<&Item> {
        self.get(0)
    }
}

impl std::fmt::Debug for BrowserRows {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_list().entries(self.iter()).finish()
    }
}

impl PartialEq for BrowserRows {
    fn eq(&self, other: &Self) -> bool {
        self.iter().eq(other.iter())
    }
}

impl From<Vec<Item>> for BrowserRows {
    fn from(items: Vec<Item>) -> Self {
        let order = Arc::from_iter(0..items.len());
        Self::new(items.into_iter().map(Arc::new).collect(), order)
    }
}

impl std::ops::Index<usize> for BrowserRows {
    type Output = Item;

    fn index(&self, at: usize) -> &Item {
        &self.items[self.order[at]]
    }
}

impl<'a> IntoIterator for &'a BrowserRows {
    type Item = &'a Item;
    type IntoIter = BrowserRowsIter<'a>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

pub struct BrowserRowsIter<'a> {
    items: &'a [Arc<Item>],
    order: std::slice::Iter<'a, usize>,
}

impl<'a> Iterator for BrowserRowsIter<'a> {
    type Item = &'a Item;

    fn next(&mut self) -> Option<Self::Item> {
        self.order.next().map(|id| self.items[*id].as_ref())
    }

    fn nth(&mut self, n: usize) -> Option<Self::Item> {
        self.order.nth(n).map(|id| self.items[*id].as_ref())
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.order.size_hint()
    }
}

impl ExactSizeIterator for BrowserRowsIter<'_> {}

impl DoubleEndedIterator for BrowserRowsIter<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.order.next_back().map(|id| self.items[*id].as_ref())
    }
}
