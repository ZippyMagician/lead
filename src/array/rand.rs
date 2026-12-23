use crate::types::list::{Array, List};
use crate::types::scalar::Scalar;

use crate::utils::error::Status;
use crate::utils::list::with_list;

use rand::RngExt;
use rand::rngs::ThreadRng;
use smallvec::SmallVec;

// Fisher-Yates
#[inline]
pub(crate) fn shuffle(rng: &mut ThreadRng, a: List, dim: usize) -> Status<List> {
    with_list!(a, |a| shuffle_inner(rng, a, dim).map(List::from))
}

#[inline]
pub(crate) fn shuffle_upto(rng: &mut ThreadRng, a: List, dim: usize, upto: usize) -> Status<List> {
    with_list!(a, |a| shuffle_inner_upto(rng, a, dim, upto).map(List::from))
}

pub(crate) fn shuffle_inner<T: Scalar>(
    rng: &mut ThreadRng, mut a: Array<T>, dim: usize,
) -> Status<Array<T>> {
    let size = a.rank()[..dim].iter().chain(std::iter::once(&1)).product();
    let mut chunks: Vec<_> = a.list_mut().chunks_exact_mut(size).collect();

    let n = chunks.len();
    for i in 0..n {
        let j = rng.random_range(i..n);
        if i != j {
            unsafe {
                // SAFETY: j in i..n (exclusive) where n == chunks.len(), thus the assertion is
                // sound.
                // The two indices are not equal as per above, and exactly `size` size, thus the
                // swap is sound too.
                std::hint::assert_unchecked(j < chunks.len());
                std::ptr::swap_nonoverlapping(chunks[i].as_mut_ptr(), chunks[j].as_mut_ptr(), size);
            }
        }
    }

    Ok(a)
}

pub(crate) fn shuffle_inner_upto<T: Scalar>(
    rng: &mut ThreadRng, mut a: Array<T>, dim: usize, m: usize,
) -> Status<Array<T>> {
    let size = a.rank()[..dim].iter().chain(std::iter::once(&1)).product();
    let mut chunks: Vec<_> = a.list_mut().chunks_exact_mut(size).collect();

    let n = chunks.len();
    for i in 0..m {
        let j = rng.random_range(i..n);
        if i != j {
            unsafe {
                // SAFETY: See above
                std::hint::assert_unchecked(j < chunks.len());
                std::ptr::swap_nonoverlapping(chunks[i].as_mut_ptr(), chunks[j].as_mut_ptr(), size);
            }
        }
    }

    let mut rank: SmallVec<[usize; 2]> = SmallVec::from_slice(&a.rank()[..dim]);
    rank.push(m);
    Ok(a.sliced(0, m * size, &rank))
}
