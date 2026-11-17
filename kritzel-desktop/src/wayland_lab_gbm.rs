//! Linux ink lab only: CPU-written linear DMA-BUFs for the Wayland child surface.
use std::{
    ffi::c_void,
    fs::File,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    ptr::NonNull,
};

const ARGB8888: u32 = u32::from_le_bytes(*b"AR24");

#[link(name = "gbm")]
unsafe extern "C" {
    fn gbm_create_device(fd: i32) -> *mut c_void;
    fn gbm_device_destroy(device: *mut c_void);
    fn gbm_bo_create(device: *mut c_void, w: u32, h: u32, format: u32, usage: u32) -> *mut c_void;
    fn gbm_bo_destroy(bo: *mut c_void);
    fn gbm_bo_get_fd(bo: *mut c_void) -> i32;
    fn gbm_bo_get_stride(bo: *mut c_void) -> u32;
    fn gbm_bo_get_modifier(bo: *mut c_void) -> u64;
    fn gbm_bo_map(
        bo: *mut c_void,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        flags: u32,
        stride: *mut u32,
        cookie: *mut *mut c_void,
    ) -> *mut c_void;
    fn gbm_bo_unmap(bo: *mut c_void, cookie: *mut c_void);
}

struct Device(NonNull<c_void>, File);
struct Buffer(NonNull<c_void>);

pub(super) struct Pool {
    buffers: Vec<Buffer>,
    _device: Device,
    width: u32,
    height: u32,
}

// SAFETY: The pool owns its buffers and device. Calls occur under the child surface lock.
unsafe impl Send for Pool {}

impl Pool {
    pub(super) fn new(width: u32, height: u32, count: usize) -> Option<Self> {
        let node = std::env::var_os("KRITZEL_INK_LAB_RENDER_NODE")
            .unwrap_or_else(|| "/dev/dri/renderD128".into());
        let file = File::options().read(true).write(true).open(node).ok()?;
        let device = Device(
            NonNull::new(unsafe { gbm_create_device(file.as_raw_fd()) })?,
            file,
        );
        // GBM_BO_USE_SCANOUT | GBM_BO_USE_RENDERING | GBM_BO_USE_LINEAR
        let usage = (1 << 0) | (1 << 2) | (1 << 4);
        let buffers = (0..count)
            .map(|_| {
                NonNull::new(unsafe {
                    gbm_bo_create(device.0.as_ptr(), width, height, ARGB8888, usage)
                })
                .map(Buffer)
            })
            .collect::<Option<Vec<_>>>()?;
        let mut pool = Self {
            buffers,
            _device: device,
            width,
            height,
        };
        for index in 0..count {
            pool.write(index, |pixels, _| pixels.fill(0))?;
        }
        Some(pool)
    }

    pub(super) fn export(&self, index: usize) -> Option<(OwnedFd, u32, u64)> {
        let bo = self.buffers[index].0.as_ptr();
        let fd = unsafe { gbm_bo_get_fd(bo) };
        if fd < 0 {
            return None;
        }
        Some(unsafe {
            (
                OwnedFd::from_raw_fd(fd),
                gbm_bo_get_stride(bo),
                gbm_bo_get_modifier(bo),
            )
        })
    }

    pub(super) fn write<T>(
        &mut self,
        index: usize,
        draw: impl FnOnce(&mut [u8], usize) -> T,
    ) -> Option<T> {
        let bo = self.buffers[index].0.as_ptr();
        let mut stride = 0;
        let mut cookie = std::ptr::null_mut();
        let pixels = unsafe {
            // The previous dot outside the new damage rect must survive until we clear it.
            gbm_bo_map(
                bo,
                0,
                0,
                self.width,
                self.height,
                3,
                &mut stride,
                &mut cookie,
            )
        };
        if pixels.is_null() || pixels == libc::MAP_FAILED {
            return None;
        }
        let width = self.width as usize * 4;
        let stride = stride as usize;
        let result = (stride >= width).then(|| {
            let len = (self.height as usize - 1) * stride + width;
            draw(
                unsafe { std::slice::from_raw_parts_mut(pixels.cast(), len) },
                stride,
            )
        });
        unsafe { gbm_bo_unmap(bo, cookie) };
        result
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe { gbm_device_destroy(self.0.as_ptr()) };
        // The fd must outlive gbm_device_destroy.
        let _ = &self.1;
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe { gbm_bo_destroy(self.0.as_ptr()) };
    }
}
