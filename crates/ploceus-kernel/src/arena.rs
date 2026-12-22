//! The flat lists a body is stored in, and what is worked out from them.
//!
//! A body's lists are written to from all over the kernel, and lookups the other way round
//! (which faces meet on an edge, which edges end at a vertex) or measures of the whole body
//! are asked for thousands of times between two changes. An [`Arena`] is a `Vec` that knows
//! when it may have changed: the only way to write to it is through `DerefMut`, which forgets
//! what was derived from it. So a derived index can be kept with the list and is never stale.

use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

/// A `Vec<T>` with `D` worked out from it when first asked for, and kept until it is next
/// borrowed for writing.
pub struct Arena<T, D = ()> {
    // A build hands the same finished geometry to many checks and keeps intermediate
    // bodies for the next edit. Detach only the arena that a later feature writes.
    list: Arc<Storage<T>>,
    /// Names this content: two arenas with the same stamp hold the same values (one is a copy
    /// of the other). 0 when no one has asked since the last write.
    stamp: AtomicU64,
    derived: OnceLock<Arc<D>>,
}

// Arena also supports elements that cannot be cloned. Only Arena::clone
// can share storage, and it supplies the copy operation before sharing it.
// Thus a unique arena still supports mutation and consumption for any T.
struct Storage<T> {
    values: Vec<T>,
    copy: OnceLock<fn(&[T]) -> Vec<T>>,
}

impl<T> Clone for Storage<T> {
    fn clone(&self) -> Self {
        let copy = self.copy.get().expect("only cloneable arenas can share storage");
        Self { values: copy(&self.values), copy: self.copy.clone() }
    }
}

impl<T, D> Arena<T, D> {
    /// A number for exactly this content, never given to any other.
    pub(crate) fn stamp(&self) -> u64 {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let s = self.stamp.load(Ordering::Relaxed);
        if s != 0 {
            return s;
        }
        let new = NEXT.fetch_add(1, Ordering::Relaxed);
        // (Another thread may have named it meanwhile: its name stands.)
        self.stamp.compare_exchange(0, new, Ordering::Relaxed, Ordering::Relaxed).map_or_else(|named| named, |_| new)
    }

    /// What `make` works out from the list alone, kept until the list is next written to.
    pub(crate) fn derived(&self, make: impl FnOnce(&[T]) -> D) -> &D {
        self.derived.get_or_init(|| Arc::new(make(&self.list.values)))
    }
}

impl<T, D> Deref for Arena<T, D> {
    type Target = Vec<T>;
    #[inline]
    fn deref(&self) -> &Vec<T> {
        &self.list.values
    }
}

impl<T, D> DerefMut for Arena<T, D> {
    #[inline]
    fn deref_mut(&mut self) -> &mut Vec<T> {
        *self.stamp.get_mut() = 0;
        if self.derived.get().is_some() {
            self.derived = OnceLock::new();
        }
        &mut Arc::make_mut(&mut self.list).values
    }
}

impl<T, D> From<Vec<T>> for Arena<T, D> {
    fn from(list: Vec<T>) -> Self {
        Arena { list: Arc::new(Storage { values: list, copy: OnceLock::new() }), stamp: AtomicU64::new(0), derived: OnceLock::new() }
    }
}

impl<T, D> Default for Arena<T, D> {
    fn default() -> Self {
        Vec::new().into()
    }
}

impl<T: Clone, D> Clone for Arena<T, D> {
    fn clone(&self) -> Self {
        // (The copy shares the name and what is known: it is the same content.)
        self.list.copy.get_or_init(|| <[T]>::to_vec);
        Arena { list: self.list.clone(), stamp: AtomicU64::new(self.stamp()), derived: self.derived.clone() }
    }
}

impl<T: std::fmt::Debug, D> std::fmt::Debug for Arena<T, D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.list.values.fmt(f)
    }
}

impl<T, D> IntoIterator for Arena<T, D> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;
    fn into_iter(self) -> Self::IntoIter {
        Arc::unwrap_or_clone(self.list).values.into_iter()
    }
}

impl<'a, T, D> IntoIterator for &'a Arena<T, D> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.list.values.iter()
    }
}

impl<'a, T, D> IntoIterator for &'a mut Arena<T, D> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.deref_mut().iter_mut()
    }
}

/// For each of a run of ids, the ids listed under it, in the order they were met: one flat
/// list and where each id's part of it starts.
#[derive(Clone, Debug, Default)]
pub struct Under<I> {
    start: Vec<u32>,
    list: Vec<I>,
}

impl<I: Copy> Under<I> {
    /// From (id, what goes under it) pairs, given twice in the same order.
    pub(crate) fn new<P: Iterator<Item = (usize, I)>>(pairs: impl Fn() -> P) -> Under<I> {
        let ids = pairs().map(|(k, _)| k + 1).max().unwrap_or(0);
        let mut start = vec![0u32; ids + 1];
        for (k, _) in pairs() {
            start[k + 1] += 1;
        }
        for k in 0..ids {
            start[k + 1] += start[k];
        }
        let mut next = start.clone();
        let Some((_, any)) = pairs().next() else { return Under { start, list: Vec::new() } };
        let mut list = vec![any; start[ids] as usize];
        for (k, i) in pairs() {
            list[next[k] as usize] = i;
            next[k] += 1;
        }
        Under { start, list }
    }

    /// What is listed under `k` (nothing for an id past the last).
    pub(crate) fn of(&self, k: usize) -> &[I] {
        match (self.start.get(k), self.start.get(k + 1)) {
            (Some(&a), Some(&b)) => &self.list[a as usize..b as usize],
            _ => &[],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What was worked out goes with the first write, in that copy only.
    #[test]
    fn a_write_forgets_what_was_derived() {
        let mut a: Arena<u32, u32> = vec![1, 2, 3].into();
        let sum = |a: &Arena<u32, u32>| *a.derived(|l| l.iter().sum());
        assert_eq!(sum(&a), 6);
        let (b, named) = (a.clone(), a.stamp());
        assert!(Arc::ptr_eq(&a.list, &b.list));
        assert_eq!(b.stamp(), named);
        a.push(4);
        assert_eq!((sum(&a), sum(&b)), (10, 6));
        assert!(a.stamp() != named && b.stamp() == named);
        a[0] = 5;
        assert_eq!(sum(&a), 14);
        for x in &mut a {
            *x = 1;
        }
        assert_eq!(sum(&a), 4);
    }

    #[test]
    fn unshared_storage_needs_no_clone() {
        struct Item(u32);
        let mut items: Arena<Item> = vec![Item(1)].into();
        items[0].0 += 1;
        assert_eq!(items.into_iter().next().unwrap().0, 2);
    }

    #[test]
    fn under_lists_in_the_order_met() {
        let pairs = [(2usize, 'a'), (0, 'b'), (2, 'c')];
        let u = Under::new(|| pairs.iter().copied());
        assert_eq!((u.of(0), u.of(1), u.of(2), u.of(9)), (&['b'][..], &[][..], &['a', 'c'][..], &[][..]));
    }
}
