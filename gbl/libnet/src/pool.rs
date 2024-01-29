// Copyright 2024he Android Open Source Project
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use core::cell::RefCell;
use core::mem::{align_of, size_of};
use zerocopy::{AsBytes, FromBytes, FromZeroes, Ref};

/// `TokenPointer` is used to as the `next/prev` pointer for link list nodes. It wraps a usize and
/// represents the 1-based index of the token in the token pool array. The value of 0 is used to
/// represent NULL. We don't use `Option<usize>` because it is not supported by zerocopy.
#[repr(C)]
#[derive(Debug, Copy, Clone, AsBytes, FromBytes, FromZeroes)]
struct TokenPointer(usize);

impl TokenPointer {
    fn null() -> Self {
        Self(0)
    }
}

impl Default for TokenPointer {
    fn default() -> Self {
        TokenPointer::null()
    }
}

// Conversion from 0-based index to `TokenPointer`.
impl From<usize> for TokenPointer {
    fn from(val: usize) -> Self {
        Some(val).into()
    }
}

// Conversion from optional of 0-based index to `TokenPointer`. None converts to NULL.
impl From<Option<usize>> for TokenPointer {
    fn from(val: Option<usize>) -> Self {
        Self(val.map(|v| v.checked_add(1).unwrap()).unwrap_or(0))
    }
}

// Conversion from `TokenPointer` to an option of 0-based index.
impl Into<Option<usize>> for TokenPointer {
    fn into(self) -> Option<usize> {
        match self.0 {
            0 => None,
            v => Some(v.checked_sub(1).unwrap()),
        }
    }
}

/// `TokenMetadata` contains the next/prev pointer for list construction and a flag indicating
/// whether it is in use.
#[repr(C, packed)]
#[derive(Debug, Copy, Clone, AsBytes, FromBytes, FromZeroes)]
struct TokenMetadata {
    next: TokenPointer,
    prev: TokenPointer,
    in_use: u8,
}

impl Default for TokenMetadata {
    fn default() -> Self {
        Self { next: TokenPointer::null(), prev: TokenPointer::null(), in_use: 0 }
    }
}

/// `TokenAllocator` initializes as set of `usize` integers from a user provided buffer, and
/// provide APIs for allocation/deallocation.
#[derive(Debug)]
struct TokenAllocator<'a> {
    available: usize,
    tokens: &'a mut [usize],
    metadata: &'a mut [TokenMetadata],
}

impl<'a> TokenAllocator<'a> {
    /// Creates and initializes a `TokenAllocator` with the given capacity from a buffer.
    fn new(buffer: &'a mut [u8], capacity: Option<usize>) -> Option<(Self, &mut [u8])> {
        let capacity = capacity.unwrap_or(Self::capacity_from_size(buffer.len()));
        if capacity == 0 || Self::required_buffer_size(capacity)? > buffer.len() {
            return None;
        }

        let remains = aligned_subslice(buffer, align_of::<usize>())?;
        let (tokens, remains) = Ref::<&mut [u8], [usize]>::new_slice_from_prefix(remains, capacity)
            .map(|(arr, rem)| (arr.into_mut_slice(), rem))?;

        let remains = aligned_subslice(remains, align_of::<TokenMetadata>())?;
        let (metadata, remains) =
            Ref::<&mut [u8], [TokenMetadata]>::new_slice_from_prefix(remains, capacity)
                .map(|(arr, rem)| (arr.into_mut_slice(), rem))?;

        tokens.iter_mut().enumerate().for_each(|(token, ele)| *ele = capacity - 1 - token);
        metadata.iter_mut().for_each(|v| *v = Default::default());
        Some((Self { available: capacity, tokens: tokens, metadata: metadata }, remains))
    }

    /// Maximum memory overhead for handling alignment when initializing.
    fn alignment_overhead() -> usize {
        (align_of::<usize>() - 1) + (align_of::<TokenMetadata>() - 1)
    }

    /// Memory space required for one token.
    fn unit_token_cost() -> usize {
        size_of::<usize>() + size_of::<TokenMetadata>()
    }

    /// Computes the buffer size required for a given capacity
    fn required_buffer_size(capacity: usize) -> Option<usize> {
        Self::alignment_overhead().checked_add(Self::unit_token_cost().checked_mul(capacity)?)
    }

    /// Computes the capacity achievable from a bytes buffer size, and object size.
    fn capacity_from_size(buf_size: usize) -> usize {
        buf_size.checked_sub(Self::alignment_overhead()).unwrap_or(0) / Self::unit_token_cost()
    }

    /// Allocates an token.
    ///
    /// Returns the allocated index on success. None otherwise.
    fn allocate(&mut self) -> Option<usize> {
        match self.available > 0 {
            true => {
                let token = self.tokens[self.available - 1];
                assert_eq!(self.metadata[token].in_use, 0, "token in use");
                self.available -= 1;
                self.disconnect(token);
                self.metadata[token].in_use = 1;
                Some(token)
            }
            _ => None,
        }
    }

    /// Deallocates a token.
    fn deallocate(&mut self, token: usize) {
        assert_eq!(self.metadata[token].in_use, 1, "token double freed");
        self.metadata[token].in_use = 0;
        self.disconnect(token);
        self.tokens[self.available] = token;
        self.available += 1;
    }

    /// Connects the `prev/next` pointers of two tokens. Passing None means settting the
    /// `next/prev` pointer of the other predecessor/successor node to `TokenPointer::null()`.
    fn connect(&mut self, predecessor: Option<usize>, successor: Option<usize>) {
        if let Some(predecessor) = predecessor {
            self.metadata[predecessor].next = successor.into();
        }

        if let Some(successor) = successor {
            self.metadata[successor].prev = predecessor.into();
        }
    }

    /// Resets the `prev/next' pointer of a token to null.
    fn disconnect(&mut self, token: usize) {
        self.metadata[token].next = TokenPointer::null();
        self.metadata[token].prev = TokenPointer::null();
    }
}

/// `TokenPool` initializes a set of tokens from user provided buffer and provides APIs for
/// allocating/deallocating instances of `ScopedToken`, each of which contains a unique `usize`
/// from range [0..N) where N is the total number of tokens.
///
/// It's mainly for use with another user object array/pool to implement an object pool allocator.
#[derive(Debug)]
pub struct TokenPool<'a>(RefCell<TokenAllocator<'a>>);

impl<'a> TokenPool<'a> {
    /// Craetes a new instance of pool
    pub fn new(buffer: &'a mut [u8], capacity: Option<usize>) -> Option<(Self, &'a mut [u8])> {
        TokenAllocator::new(buffer, capacity)
            .map(|(allocator, rem)| (Self(RefCell::new(allocator)), rem))
    }

    /// Get the total size of the pool.
    pub fn size(&self) -> usize {
        self.0.borrow().tokens.len()
    }

    /// Gets the number of currently available tokens.
    pub fn available(&self) -> usize {
        self.0.borrow().available
    }

    /// Allocates a new token.
    pub fn allocate<'b>(&'b self) -> Option<ScopedToken<'a, 'b>> {
        ScopedToken::new(self)
    }

    /// Computes the buffer size required for a given capacity
    pub fn required_buffer_size(capacity: usize) -> Option<usize> {
        TokenAllocator::required_buffer_size(capacity)
    }

    /// Computes the capacity achievable from a bytes buffer size, and object size.
    pub fn capacity_from_size(buf_size: usize) -> usize {
        TokenAllocator::capacity_from_size(buf_size)
    }
}

/// A data structure that represents an allocated pool token. It auto deallocates the token when
/// it goes out of scope.
#[derive(Debug)]
pub struct ScopedToken<'a, 'b> {
    token: Option<usize>,
    pool: &'b TokenPool<'a>,
}

impl<'a, 'b> ScopedToken<'a, 'b> {
    /// Allocates and create a new token
    pub fn new(pool: &'b TokenPool<'a>) -> Option<Self> {
        Some(Self::from(pool.0.borrow_mut().allocate()?, pool))
    }

    /// Returns the identity of this token.
    pub fn id(&self) -> usize {
        self.token.unwrap()
    }

    /// Takes ownership of an token by index and its pool.
    fn from(token: usize, pool: &'b TokenPool<'a>) -> Self {
        Self { token: Some(token), pool: pool }
    }

    /// Returns the index and leaks this token.
    fn take(&mut self) -> usize {
        self.token.take().unwrap()
    }

    /// Returns the owner pool.
    pub fn pool(&self) -> &'b TokenPool<'a> {
        self.pool
    }
}

impl Drop for ScopedToken<'_, '_> {
    fn drop(&mut self) {
        if let Some(token) = self.token {
            self.pool.0.borrow_mut().deallocate(token);
        }
    }
}

/// A link list like data structure for `ScopedToken`.
#[derive(Debug)]
pub struct ScopedTokenList<'a, 'b> {
    head: Option<usize>,
    tail: Option<usize>,
    size: usize,
    pool: &'b TokenPool<'a>,
}

impl<'a, 'b> ScopedTokenList<'a, 'b> {
    /// Creates a new instance.
    pub fn new(pool: &'b TokenPool<'a>) -> Self {
        Self { head: None, tail: None, size: 0, pool: pool }
    }

    /// Gets the id of the first token.
    pub fn front(&self) -> Option<usize> {
        self.head
    }

    /// Get the id of the last token.
    pub fn back(&self) -> Option<usize> {
        self.tail
    }

    /// Pops the token at the front.
    pub fn pop_front(&mut self) -> Option<ScopedToken<'a, 'b>> {
        let curr = self.head?;
        self.head = self.pool.0.borrow_mut().metadata[curr].next.into();
        self.size = self.size.checked_sub(1).unwrap();
        self.pool.0.borrow_mut().connect(None, self.head);
        self.pool.0.borrow_mut().disconnect(curr);
        assert_eq!(self.size == 0, self.head.is_none());
        Some(ScopedToken::from(curr, &self.pool))
    }

    /// Pushes a token at the back.
    pub fn push_back(&mut self, mut scoped_token: ScopedToken<'a, 'b>) {
        assert!(core::ptr::eq(scoped_token.pool, self.pool));
        let token = scoped_token.take();
        if self.size == 0 {
            self.head = Some(token);
        } else {
            self.pool.0.borrow_mut().connect(self.tail, Some(token));
        }
        self.tail = Some(token);
        self.pool.0.borrow_mut().connect(self.tail, None);
        self.size = self.size.checked_add(1).unwrap();
    }

    /// Pushes an token at the front.
    pub fn push_front(&mut self, mut scoped_token: ScopedToken<'a, 'b>) {
        assert!(core::ptr::eq(scoped_token.pool, self.pool));
        if self.size == 0 {
            self.push_back(scoped_token);
            return;
        }
        let token = scoped_token.take();
        self.pool.0.borrow_mut().connect(Some(token), self.head);
        self.head = Some(token);
        self.size = self.size.checked_add(1).unwrap();
    }

    /// Inserts a new token before the first matched token by closure `f`. The closure takes 2
    /// arguments: 1. the id of the candidate token to insert before and 2. id of the input
    /// token.
    ///
    /// One use case of this method is performing ordered insertion to behave as a priority queue.
    ///
    /// If no element is matched, the new token is push at the back.
    pub fn insert_before<F>(&mut self, mut scoped_token: ScopedToken<'a, 'b>, mut f: F)
    where
        F: FnMut(usize, usize) -> bool,
    {
        assert!(core::ptr::eq(scoped_token.pool, self.pool));
        if let Some(pos) = self.into_iter().find(|v| f(*v, scoped_token.id())) {
            let mut pool = self.pool.0.borrow_mut();
            let prev = pool.metadata[pos].prev.into();
            pool.connect(prev, Some(scoped_token.id()));
            pool.connect(Some(scoped_token.id()), Some(pos));
            if pos == self.head.unwrap() {
                self.head = Some(scoped_token.id());
            }
            self.size = self.size.checked_add(1).unwrap();
            let _ = scoped_token.take();
        } else {
            self.push_back(scoped_token);
        }
    }

    /// Returns the total size of the list.
    pub fn size(&self) -> usize {
        self.size
    }

    /// Returns the shared reference to the token pool.
    pub fn pool(&self) -> &'b TokenPool<'a> {
        self.pool
    }
}

impl Drop for ScopedTokenList<'_, '_> {
    fn drop(&mut self) {
        while self.pop_front().is_some() {}
    }
}

/// Iterator type for `ScopedTokenList`
#[derive(Debug)]
pub struct ScopedTokenListIterator<'a, 'b> {
    pool: &'b TokenPool<'a>,
    curr: Option<usize>,
}

impl<'a, 'b> Iterator for ScopedTokenListIterator<'a, 'b> {
    type Item = usize;

    fn next(&mut self) -> Option<Self::Item> {
        let token = self.curr?;
        self.curr = self.pool.0.borrow_mut().metadata[token].next.into();
        Some(token)
    }
}

impl<'a, 'b, 'c> IntoIterator for &'c ScopedTokenList<'a, 'b> {
    type Item = usize;
    type IntoIter = ScopedTokenListIterator<'a, 'b>;

    fn into_iter(self) -> Self::IntoIter {
        ScopedTokenListIterator { pool: self.pool, curr: self.head }
    }
}

/// Creates a `TokenAllocator` and a `&mut [T]` with the same capacity, which can be used together
/// to implement pool object allocation.
///
/// If `capacity` is None, the function will try to use all the buffer.
///
/// `T` must implement `zerocopy::AsBytes + zerocopy::FromBytes + zerocopy::FromZeroes`
pub fn new_token_and_object_pool<T: AsBytes + FromBytes + FromZeroes>(
    buffer: &mut [u8],
    capacity: Option<usize>,
) -> Option<(TokenPool, &mut [T], &mut [u8])> {
    match capacity.unwrap_or({
        let alignment_overhead =
            TokenAllocator::alignment_overhead().checked_add(align_of::<T>() - 1)?;
        let unit_cost = TokenAllocator::unit_token_cost().checked_add(size_of::<T>())?;
        buffer.len().checked_sub(alignment_overhead)? / unit_cost
    }) {
        cap if cap == 0 => None,
        cap => {
            let (allocator, rem) = TokenPool::new(buffer, Some(cap))?;
            let rem = aligned_subslice(rem, align_of::<T>())?;
            let (objects, rem) = Ref::<_, [T]>::new_slice_from_prefix(rem, cap)
                .map(|(arr, rem)| (arr.into_mut_slice(), rem))?;
            Some((allocator, objects, rem))
        }
    }
}

/// A helper for getting a subslice with an aligned address.
fn aligned_subslice(buffer: &mut [u8], alignment: usize) -> Option<&mut [u8]> {
    let addr = buffer.as_ptr() as usize;
    let aligned_offset = addr
        .checked_add(alignment - 1)?
        .checked_div(alignment)?
        .checked_mul(alignment)?
        .checked_sub(addr)?;
    buffer.get_mut(aligned_offset..)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn token_pool() {
        let capacity: usize = 32;
        let mut buffer = vec![0u8; TokenPool::required_buffer_size(capacity).unwrap()];
        let (token_pool, _) = TokenPool::new(&mut buffer[..], Some(capacity)).unwrap();
        assert_eq!(token_pool.size(), capacity);
        {
            let mut owned_frames = Vec::<ScopedToken>::new();
            while let Some(allocated) = ScopedToken::new(&token_pool) {
                owned_frames.push(allocated);
            }
            assert_eq!(token_pool.available(), 0);
        }
        assert_eq!(token_pool.available(), capacity);
    }

    #[test]
    fn token_pool_buffer_too_small() {
        let capacity: usize = 32;
        let mut buffer = vec![0u8; TokenPool::required_buffer_size(capacity).unwrap() - 1];
        assert!(TokenPool::new(&mut buffer[..], Some(capacity)).is_none());
        assert!(TokenPool::new(&mut buffer[..], Some(0)).is_none());
    }

    #[test]
    fn token_list() {
        let capacity: usize = 32;
        let mut buffer = vec![0u8; TokenPool::required_buffer_size(capacity).unwrap()];
        let (token_pool, _) = TokenPool::new(&mut buffer[..], Some(capacity)).unwrap();
        assert_eq!(token_pool.size(), capacity);
        {
            let mut token_list = ScopedTokenList::new(&token_pool);
            while let Some(allocated) = ScopedToken::new(&token_pool) {
                token_list.push_back(allocated);
            }
            assert_eq!(token_pool.available(), 0);
            assert_eq!(token_list.size(), capacity);

            // Now pop_front() and push_front() to another list to reverse the elements.
            let mut expected_ids = token_list.into_iter().collect::<Vec<_>>();
            expected_ids.reverse();
            let mut token_list_rev = ScopedTokenList::new(&token_pool);
            while let Some(pop) = token_list.pop_front() {
                token_list_rev.push_front(pop);
            }
            let ids_rev = token_list_rev.into_iter().collect::<Vec<_>>();
            assert_eq!(expected_ids, ids_rev);
        }
        assert_eq!(token_pool.available(), capacity);
    }

    #[test]
    fn token_list_insert_before() {
        let capacity: usize = 5;
        let mut buffer = vec![
            0u8;
            TokenPool::required_buffer_size(capacity).unwrap()
                + (capacity + 1) * size_of::<usize>()
        ];
        let (token_pool, data, _) =
            new_token_and_object_pool::<usize>(&mut buffer[..], Some(capacity)).unwrap();
        {
            let mut token_list = ScopedTokenList::new(&token_pool);

            // Creates 5 tokens and initializes the data they map to.
            let token_1 = ScopedToken::new(&token_pool).unwrap();
            data[token_1.id()] = 1;
            let token_2 = ScopedToken::new(&token_pool).unwrap();
            data[token_2.id()] = 2;
            let token_3 = ScopedToken::new(&token_pool).unwrap();
            data[token_3.id()] = 3;
            let token_4 = ScopedToken::new(&token_pool).unwrap();
            data[token_4.id()] = 4;
            let token_5 = ScopedToken::new(&token_pool).unwrap();
            data[token_5.id()] = 5;

            token_list.push_back(token_2);
            token_list.push_back(token_4);
            assert_eq!(token_list.size(), 2);
            assert_eq!(token_list.into_iter().map(|v| data[v]).collect::<Vec<_>>(), [2, 4]);

            token_list.insert_before(token_1, |curr, cand| data[curr] > data[cand]);
            assert_eq!(token_list.into_iter().map(|v| data[v]).collect::<Vec<_>>(), [1, 2, 4]);
            token_list.insert_before(token_3, |curr, cand| data[curr] > data[cand]);
            assert_eq!(token_list.into_iter().map(|v| data[v]).collect::<Vec<_>>(), [1, 2, 3, 4]);
            token_list.insert_before(token_5, |curr, cand| data[curr] > data[cand]);
            assert_eq!(
                token_list.into_iter().map(|v| data[v]).collect::<Vec<_>>(),
                [1, 2, 3, 4, 5]
            );
            assert_eq!(token_list.size(), 5);
        }
        assert_eq!(token_pool.available(), capacity);
    }
}
