//! Return unused heap caches to the system.
use windows_sys::Win32::System::{
    Memory::{GetProcessHeap, HeapOptimizeResources, HeapSetInformation},
    SystemServices::{
        HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, HEAP_OPTIMIZE_RESOURCES_INFORMATION,
    },
};

pub fn release_startup_allocations() {
    let info = HEAP_OPTIMIZE_RESOURCES_INFORMATION {
        Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION,
        Flags: 0,
    };
    // SAFETY: Only the process heap's unused caches are eligible for release.
    // The structure and its size remain valid throughout the synchronous call.
    unsafe {
        HeapSetInformation(
            GetProcessHeap(),
            HeapOptimizeResources,
            (&raw const info).cast(),
            std::mem::size_of_val(&info),
        );
    }
}
