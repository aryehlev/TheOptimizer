//! For the local toolchain only: what Bun's sources use of
//! `std::io::{BorrowedBuf, BorrowedCursor}` as they are in the nightly that
//! Bun is built with (generic over the item, no record of what is
//! initialized).  The runners build with that nightly and without this file.
use core::marker::PhantomData;
use core::mem::MaybeUninit;

pub struct BorrowedBuf<'data, T> {
    data: *mut MaybeUninit<T>,
    capacity: usize,
    filled: usize,
    _borrow: PhantomData<&'data mut [MaybeUninit<T>]>,
}

impl<'data, T> From<&'data mut [T]> for BorrowedBuf<'data, T> {
    fn from(slice: &'data mut [T]) -> Self {
        Self { data: slice.as_mut_ptr().cast(), capacity: slice.len(), filled: 0, _borrow: PhantomData }
    }
}

impl<'data, T> From<&'data mut [MaybeUninit<T>]> for BorrowedBuf<'data, T> {
    fn from(slice: &'data mut [MaybeUninit<T>]) -> Self {
        Self { data: slice.as_mut_ptr(), capacity: slice.len(), filled: 0, _borrow: PhantomData }
    }
}

impl<'data, T> BorrowedBuf<'data, T> {
    pub fn len(&self) -> usize {
        self.filled
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn clear(&mut self) -> &mut Self {
        self.filled = 0;
        self
    }

    pub fn unfilled<'this>(&'this mut self) -> BorrowedCursor<'this, T> {
        BorrowedCursor { data: self.data, capacity: self.capacity, filled: &mut self.filled, _borrow: PhantomData }
    }
}

pub struct BorrowedCursor<'a, T> {
    data: *mut MaybeUninit<T>,
    capacity: usize,
    filled: &'a mut usize,
    _borrow: PhantomData<&'a mut [MaybeUninit<T>]>,
}

impl<'a, T> BorrowedCursor<'a, T> {
    pub fn capacity(&self) -> usize {
        self.capacity - *self.filled
    }

    /// # Safety
    /// As for the one in std.
    pub unsafe fn as_mut(&mut self) -> &mut [MaybeUninit<T>] {
        // SAFETY: the rest of the borrowed slice.
        unsafe { core::slice::from_raw_parts_mut(self.data.add(*self.filled), self.capacity - *self.filled) }
    }

    /// # Safety
    /// So many items have been written.
    pub unsafe fn advance(&mut self, count: usize) -> &mut Self {
        assert!(count <= self.capacity());
        *self.filled += count;
        self
    }

    pub fn append(&mut self, items: &[T])
    where
        T: Copy,
    {
        assert!(items.len() <= self.capacity());
        // SAFETY: there is room for them, and they do not overlap what is borrowed mutably.
        unsafe {
            core::ptr::copy_nonoverlapping(items.as_ptr().cast(), self.data.add(*self.filled), items.len());
        }
        *self.filled += items.len();
    }

    pub fn with_unfilled_buf<R>(&mut self, use_it: impl FnOnce(&mut BorrowedBuf<'_, T>) -> R) -> R {
        // SAFETY: the rest of the borrowed slice.
        let mut inner = BorrowedBuf {
            data: unsafe { self.data.add(*self.filled) },
            capacity: self.capacity - *self.filled,
            filled: 0,
            _borrow: PhantomData,
        };
        let result = use_it(&mut inner);
        *self.filled += inner.filled;
        result
    }
}
