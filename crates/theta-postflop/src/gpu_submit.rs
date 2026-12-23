//! Commits Metal command buffers and waits for them, their status and error checked: theta-runtime's `metal_submit`
//! (shared with theta-preflop's Metal kernel since 2026-12-22), under the name this crate's kernels use.

pub(crate) use theta_runtime::metal_submit::{command_buffer, commit, CommandBuffer, Submitted};

#[cfg(test)]
mod tests {
    use objc2_metal::{MTLCreateSystemDefaultDevice, MTLDevice};

    /// A buffer Metal cannot give (over its largest length: refused at once, nothing is allocated) is an error.
    #[test]
    #[cfg_attr(miri, ignore = "Metal")]
    fn an_oversized_buffer_is_an_error() {
        let Some(dev) = MTLCreateSystemDefaultDevice() else {
            return;
        };
        assert!(crate::gpu::zeros(&dev, dev.maxBufferLength() + (1 << 20)).is_err());
    }
}
