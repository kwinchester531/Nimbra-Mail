//! The large blocks of the app's memory on a Mac (a decoded picture, a mailbox's index read
//! from the disk): each has pages of its own, which go back to the system when it is freed.
//!
//! macOS's allocator keeps a freed large block for the next one, and its pages count as the
//! app's own. On macOS 27 `malloc_zone_pressure_relief` (`memory`) no longer hands them back:
//! a mailbox of 50,000 emails left 36 MB behind at every launch. glibc is told the same of its
//! own large blocks (`memory::shape_heap`).
//!
//! Only what Rust allocates comes here: SQLite, WebKit and the system's frameworks have the
//! system's allocator, as does every smaller block.

use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr::null_mut;

/// Blocks from this size up have pages of their own. Large enough that what it costs (a call
/// to the system, and its pages made zero again) is little beside filling them.
const LARGE: usize = 1024 * 1024;

pub struct Memory;

#[cfg(not(test))]
#[global_allocator]
static MEMORY: Memory = Memory;

/// Whether a block of `layout` has pages of its own. Told from the layout alone, which is the
/// same when the block is freed. A page is 4 KiB on an Intel Mac, 16 KiB on the others.
fn is_large(layout: Layout) -> bool {
    layout.size() >= LARGE && layout.align() <= 4096
}

/// Pages for `bytes`, all zero; null when the system has none.
fn pages(bytes: usize) -> *mut u8 {
    // SAFETY: a new private mapping, at an address the system picks.
    let made = unsafe {
        libc::mmap(
            null_mut(),
            bytes,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANON,
            -1,
            0,
        )
    };
    if made == libc::MAP_FAILED {
        return null_mut();
    }
    made.cast()
}

// SAFETY: a large block is a mapping of its own, of its layout's size and aligned to a page;
// every other one is the system allocator's. Which it is, `is_large` tells from its layout.
unsafe impl GlobalAlloc for Memory {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if is_large(layout) {
            return pages(layout.size());
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if is_large(layout) {
            return pages(layout.size());
        }
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        if is_large(layout) {
            // It cannot fail for a whole mapping; if it did, its pages would only be kept.
            unsafe { libc::munmap(block.cast(), layout.size()) };
            return;
        }
        unsafe { System.dealloc(block, layout) }
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, bytes: usize) -> *mut u8 {
        let new = unsafe { Layout::from_size_align_unchecked(bytes, layout.align()) };
        if !is_large(layout) && !is_large(new) {
            return unsafe { System.realloc(block, layout, bytes) };
        }
        let made = unsafe { self.alloc(new) };
        if !made.is_null() {
            unsafe {
                block.copy_to_nonoverlapping(made, layout.size().min(bytes));
                self.dealloc(block, layout);
            }
        }
        made
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the system counts as this process's own memory.
    fn own() -> u64 {
        // SAFETY: a plain structure of numbers, filled by the call for this very process.
        unsafe {
            let mut usage: libc::rusage_info_v4 = std::mem::zeroed();
            let told = libc::proc_pid_rusage(
                libc::getpid(),
                libc::RUSAGE_INFO_V4,
                (&raw mut usage).cast(),
            );
            assert_eq!(told, 0);
            usage.ri_phys_footprint
        }
    }

    #[test]
    fn a_large_block_freed_goes_back_to_the_system() {
        const SIZE: usize = 256 * LARGE;
        let layout = Layout::from_size_align(SIZE, 8).expect("a layout");
        let before = own();
        // SAFETY: written within its size, then freed with the layout it was made with.
        let peak = unsafe {
            let block = Memory.alloc(layout);
            assert!(!block.is_null());
            block.write_bytes(1, SIZE);
            let peak = own();
            assert!(peak > before + 200 * LARGE as u64);
            Memory.dealloc(block, layout);
            peak
        };
        assert!(peak.saturating_sub(own()) > 200 * LARGE as u64);
    }

    #[test]
    fn a_block_keeps_what_it_has_as_it_grows_and_shrinks_past_the_limit() {
        let mut layout = Layout::from_size_align(1000, 8).expect("a layout");
        // SAFETY: each size is the block's own layout when it is read, changed and freed.
        unsafe {
            let mut block = Memory.alloc(layout);
            assert!(!block.is_null());
            for i in 0..1000 {
                block.add(i).write(i as u8);
            }
            let mut tail = false;
            for bytes in [
                LARGE - 1,
                LARGE,
                LARGE + 16,
                3 * LARGE + 5,
                LARGE + 16,
                1000,
            ] {
                block = Memory.realloc(block, layout, bytes);
                assert!(!block.is_null());
                layout = Layout::from_size_align(bytes, 8).expect("a layout");
                assert!((0..1000).all(|i| block.add(i).read() == i as u8), "{bytes}");
                if tail && bytes >= LARGE + 16 {
                    assert!(
                        (0..16).all(|i| block.add(LARGE + i).read() == (i + 1) as u8),
                        "{bytes}"
                    );
                }
                if !tail && bytes >= LARGE + 16 {
                    for i in 0..16 {
                        block.add(LARGE + i).write((i + 1) as u8);
                    }
                    tail = true;
                }
            }
            Memory.dealloc(block, layout);

            let zero = Layout::from_size_align(LARGE, 8).expect("a layout");
            let block = Memory.alloc_zeroed(zero);
            assert!(!block.is_null());
            assert!((0..LARGE).all(|i| block.add(i).read() == 0));
            Memory.dealloc(block, zero);

            let aligned = Layout::from_size_align(LARGE, 8192).expect("a layout");
            let block = Memory.alloc(aligned);
            assert!(!block.is_null());
            assert_eq!(block.align_offset(8192), 0);
            block.write(0x42);
            block.add(LARGE - 1).write(0x24);
            let grown = Layout::from_size_align(2 * LARGE, 8192).expect("a layout");
            let block = Memory.realloc(block, aligned, grown.size());
            assert!(!block.is_null());
            assert_eq!(block.align_offset(8192), 0);
            assert_eq!(block.read(), 0x42);
            assert_eq!(block.add(LARGE - 1).read(), 0x24);
            Memory.dealloc(block, grown);
        }
    }
}
