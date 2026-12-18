use super::*;

#[test]
fn host_allocator_round_trips() {
    let host = Host::new();
    let ops = host.raw_ops();
    let alloc = ops.roc_alloc.unwrap();
    let realloc = ops.roc_realloc.unwrap();
    let dealloc = ops.roc_dealloc.unwrap();

    unsafe {
        let ptr = alloc(host.raw_ops() as *const _ as *mut _, 16, 16);
        assert_eq!(ptr as usize % 16, 0);
        ptr.cast::<u8>().write_bytes(0x5a, 16);
        let ptr = realloc(host.raw_ops() as *const _ as *mut _, ptr, 32, 16);
        assert_eq!(ptr as usize % 16, 0);
        let bytes = core::slice::from_raw_parts(ptr.cast::<u8>(), 16);
        assert!(bytes.iter().all(|b| *b == 0x5a));
        dealloc(host.raw_ops() as *const _ as *mut _, ptr, 16);
    }
}

#[test]
fn host_allocator_handles_misaligned_request() {
    let host = Host::new();
    let ops = host.raw_ops();
    let alloc = ops.roc_alloc.unwrap();
    let dealloc = ops.roc_dealloc.unwrap();
    unsafe {
        let ptr = alloc(host.raw_ops() as *const _ as *mut _, 7, 1);
        assert!(!ptr.is_null());
        dealloc(host.raw_ops() as *const _ as *mut _, ptr, 1);
    }
}
