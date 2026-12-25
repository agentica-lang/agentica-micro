//! The image with the texts (`crate::letters`) and what a frame adds to it.

use super::scene::HostBuffer;
use super::{
    BufferImageCopy, Extent3d, Handle, ImageMemoryBarrier, Offset3d, Renderer, SubresourceLayers,
    SubresourceRange, TextureEntry, Trouble, vkCmdCopyBufferToImage, vkCmdPipelineBarrier,
    vkDeviceWaitIdle,
};
use crate::gpu::TextureKey;
use crate::letters::{COLUMNS, Letters, ROWS};

/// What stays from one frame to the next.
#[derive(Default)]
pub(super) struct Texts {
    pub(super) letters: Letters,
    image: Option<TextureEntry>,
    staging: Option<HostBuffer>,
}

impl Texts {
    pub(super) fn set(&self) -> Option<Handle> {
        self.image.as_ref().map(|image| image.set)
    }
}

impl Renderer {
    /// Makes what the new texts need, before the frame is taken.
    // SAFETY: called on the render thread, which owns every handle, with no
    // frame in flight.
    pub(super) unsafe fn prepare_texts(&mut self) -> std::result::Result<(), Trouble> {
        const TRANSFER_SOURCE: u32 = 0x1;
        // They may be of an earlier frame, which was refused.
        let new = !self.texts.letters.fresh.is_empty();
        // SAFETY: as this function.
        unsafe {
            if self.texts.image.is_none() && new {
                let made = self.make_texture_entry(TextureKey::LETTERS, &vec![0; COLUMNS * ROWS]);
                let failed = Trouble::Device("no image for the texts");
                self.texts.image = Some(made.ok_or(failed)?);
            }
            let pixels = &self.texts.letters.pixels;
            if !pixels.is_empty() {
                let bytes = size_of_val(pixels.as_slice());
                let old = self.texts.staging.take();
                self.texts.staging = self.grown(old, bytes, TRANSFER_SOURCE);
                let failed = Trouble::Device("no buffer for the texts");
                let staging = self.texts.staging.as_ref().ok_or(failed)?;
                let from = self.texts.letters.pixels.as_ptr();
                std::ptr::copy_nonoverlapping(from.cast::<u8>(), staging.mapped, bytes);
            }
            Ok(())
        }
    }

    /// Copies the new texts into the image, before the pass that draws them.
    /// `false` when it copied nothing.
    // SAFETY: as `prepare_texts`, with `commands` open and out of a pass.
    pub(super) unsafe fn record_texts(&self, commands: Handle) -> bool {
        const WRITTEN: (u32, i32, u32) = (0x1000, 7, 0x1000);
        const SAMPLED: (u32, i32, u32) = (0x20, 5, 0x80);
        let (Some(image), Some(staging)) = (&self.texts.image, &self.texts.staging) else {
            return false;
        };
        let fresh = &self.texts.letters.fresh;
        if fresh.is_empty() {
            return false;
        }
        let copies: Vec<_> = fresh
            .iter()
            .map(|fresh| BufferImageCopy {
                buffer_offset: (fresh.offset * 4) as u64,
                buffer_row_length: 0,
                buffer_image_height: 0,
                image_subresource: SubresourceLayers {
                    aspect_mask: 0x1,
                    mip_level: 0,
                    base_array_layer: 0,
                    layer_count: 1,
                },
                image_offset: Offset3d {
                    x: fresh.at[0] as i32,
                    y: fresh.at[1] as i32,
                    z: 0,
                },
                image_extent: Extent3d {
                    width: fresh.size[0] as u32,
                    height: fresh.size[1] as u32,
                    depth: 1,
                },
            })
            .collect();
        // Each side: the access, the layout and the stage.
        let turn = |from: (u32, i32, u32), to: (u32, i32, u32)| {
            let barrier = ImageMemoryBarrier {
                s_type: 45,
                next: std::ptr::null(),
                src_access_mask: from.0,
                dst_access_mask: to.0,
                old_layout: from.1,
                new_layout: to.1,
                src_queue_family_index: u32::MAX,
                dst_queue_family_index: u32::MAX,
                image: image.image,
                subresource_range: SubresourceRange {
                    aspect_mask: 0x1,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                },
            };
            let none = std::ptr::null();
            // SAFETY: as this function; the barrier lives until it returns.
            unsafe {
                vkCmdPipelineBarrier(commands, from.2, to.2, 0, 0, none, 0, none, 1, &barrier);
            }
        };
        turn(SAMPLED, WRITTEN);
        // SAFETY: as this function; `prepare_texts` made room for the pixels.
        unsafe {
            vkCmdCopyBufferToImage(
                commands,
                staging.handle,
                image.image,
                7,
                copies.len() as u32,
                copies.as_ptr(),
            );
        }
        turn(WRITTEN, SAMPLED);
        true
    }

    // SAFETY: as `prepare_texts`, once the device is idle.
    pub(super) unsafe fn drop_texts(&mut self) {
        let texts = std::mem::take(&mut self.texts);
        // SAFETY: as this function.
        unsafe {
            if let Some(image) = &texts.image {
                self.destroy_entry_handles(image);
            }
            if let Some(staging) = &texts.staging {
                self.destroy_host_buffer(staging);
            }
        }
    }

    /// `old`, or a larger one when it has less than `bytes`. `None` when the
    /// device gives none.
    // SAFETY: as `prepare_texts`; the caller gives `old` up.
    pub(super) unsafe fn grown(
        &self,
        old: Option<HostBuffer>,
        bytes: usize,
        usage: u32,
    ) -> Option<HostBuffer> {
        const LEAST: usize = 256 * 1024;
        if old.as_ref().is_some_and(|old| old.size >= bytes) {
            return old;
        }
        // SAFETY: no frame uses the old one after the wait.
        unsafe {
            if let Some(old) = old {
                vkDeviceWaitIdle(self.device);
                self.destroy_host_buffer(&old);
            }
            self.make_host_buffer(bytes.next_power_of_two().max(LEAST), usage)
        }
    }
}
