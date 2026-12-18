/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#![allow(non_camel_case_types)]

use libipc_rust::wire::{Decode, DecodeError, Decoder, Encode, File};

pub use libcore_rust::anonymous_buffer::AnonymousBuffer as Core_AnonymousBuffer;
pub use libipc_rust::TransportHandle as IPC_TransportHandle;

pub use crate::codec_id::CodecID as Media_CodecID;
pub use crate::codec_parameters::ParsedCodec as Media_ParsedCodec;
pub use crate::decoder_capabilities::DecoderCapabilities as Media_DecoderCapabilities;
pub use crate::decoder_error::DecoderError as Media_DecoderError;
pub use crate::demuxer_scan_state::DemuxerScanState as Media_DemuxerScanState;
pub use crate::frame_flags::FrameFlags as Media_FrameFlags;
pub use crate::gfx::IntSize as Gfx_IntSize;
pub use crate::invalidate_held_data::InvalidateHeldData as Media_InvalidateHeldData;
pub use crate::media_source_extensions::source_buffer_processor::AppendMode as Media_MediaSourceExtensions_AppendMode;
pub use crate::media_source_extensions::source_buffer_processor::PublishedState as Media_MediaSourceExtensions_PublishedState;
pub use crate::media_support::MediaSupportInfo as Media_MediaSupportInfo;
pub use crate::media_time::MediaTimeReader as Media_MediaTimeReader;
pub use crate::pipeline_status::PipelineCheckpoint as Media_PipelineCheckpoint;
pub use crate::pipeline_status::PipelineStatus as Media_PipelineStatus;
pub use crate::playback_debug_info::PlaybackDebugInfo as Media_PlaybackDebugInfo;
pub use crate::playback_mode::PlaybackMode as Media_PlaybackMode;
pub use crate::playback_states::available_data::AvailableData as Media_AvailableData;
pub use crate::playback_states::playback_state::PlaybackState as Media_PlaybackState;
pub use crate::seek_mode::SeekDecision as Media_SeekDecision;
pub use crate::seek_mode::SeekMode as Media_SeekMode;
pub use crate::time_ranges::Range as Media_TimeRanges_Range;
pub use crate::track::Track as Media_Track;
pub use crate::video_bitstream_metadata::VideoBitstreamMetadata as Media_VideoBitstreamMetadata;
pub use crate::video_decoder::DecodeIntent as Media_DecodeIntent;
pub use crate::video_decoder_registry::DecoderSearch as Media_DecoderSearch;
pub use crate::video_frame::VideoFramePixels as Media_VideoFramePixels;
pub use crate::video_frame_metadata::VideoFrameMetadata as Media_VideoFrameMetadata;
pub use crate::video_sink_handle::VideoSinkHandle as Media_VideoSinkHandle;

#[derive(Debug, Encode)]
pub struct ShareableBitmap {
    pub file: File,
    pub size: Gfx_IntSize,
    pub format: u32,
    pub alpha_type: u32,
}

// A Gfx::ShareableBitmap crosses IPC as a validity flag followed by this payload.
pub type Gfx_ShareableBitmap = Option<ShareableBitmap>;

impl Decode for ShareableBitmap {
    fn decode(decoder: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let file = decoder.decode()?;
        let size: Gfx_IntSize = decoder.decode()?;
        let format = decoder.decode()?;
        let alpha_type = decoder.decode()?;
        let width = i64::from(size.width());
        let height = i64::from(size.height());
        let max_dimension = i64::from(u16::MAX);
        if !(1..=max_dimension).contains(&width)
            || !(1..=max_dimension).contains(&height)
            || width.saturating_mul(height).saturating_mul(4) > i64::from(i32::MAX)
        {
            return Err(DecodeError::InvalidValue("IPC: Invalid Gfx::ShareableBitmap size"));
        }
        if !(1..=4).contains(&format) {
            return Err(DecodeError::InvalidValue("IPC: Invalid Gfx::ShareableBitmap format"));
        }
        if alpha_type > 1 {
            return Err(DecodeError::InvalidValue(
                "IPC: Invalid Gfx::ShareableBitmap alpha type",
            ));
        }
        Ok(Self {
            file,
            size,
            format,
            alpha_type,
        })
    }
}

include!(concat!(env!("OUT_DIR"), "/VideoPresentationClientEndpoint.rs"));
include!(concat!(env!("OUT_DIR"), "/VideoPresentationServerEndpoint.rs"));

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame_flags::FrameFlags;
    use crate::playback_states::available_data::AvailableData;
    use crate::playback_states::playback_state::PlaybackState;
    use crate::seek_mode::{SeekDecision, SeekMode};
    use libipc_rust::wire::{Decode, Decoder, Encode, Encoder};

    #[test]
    fn invalid_shareable_bitmap_has_no_payload() {
        let mut encoder = Encoder::new();
        encoder.encode(&Gfx_ShareableBitmap::None).unwrap();
        let (bytes, attachments) = encoder.finish();
        assert_eq!(bytes, [0]);
        assert!(attachments.is_empty());
        assert!(
            Decoder::new(&bytes, attachments)
                .decode::<Gfx_ShareableBitmap>()
                .unwrap()
                .is_none()
        );
    }

    fn expect_byte<T: Encode + Decode + PartialEq + std::fmt::Debug>(value: T, byte: u8) {
        let mut encoder = Encoder::new();
        encoder.encode(&value).unwrap();
        assert_eq!(encoder.finish().0, [byte]);
        assert_eq!(Decoder::new(&[byte], []).decode::<T>().unwrap(), value);
    }

    fn expect_refused<T: Decode>(byte: u8) {
        assert!(Decoder::new(&[byte], []).decode::<T>().is_err());
    }

    // Each of these is an enum class over u8 in C++, which goes as the value of its enumerator.
    #[test]
    fn enumerations_go_as_the_byte_of_their_enumerator() {
        expect_byte(Media_InvalidateHeldData::No, 0);
        expect_byte(Media_InvalidateHeldData::Yes, 1);
        expect_refused::<Media_InvalidateHeldData>(2);

        expect_byte(SeekMode::Accurate, 0);
        expect_byte(SeekMode::ApproximateForSpeed, 1);
        expect_byte(SeekMode::FastBefore, 2);
        expect_byte(SeekMode::FastAfter, 3);
        expect_refused::<Media_SeekMode>(4);

        expect_byte(SeekDecision::Seek, 0);
        expect_byte(SeekDecision::Skip, 1);
        expect_refused::<Media_SeekDecision>(2);

        expect_byte(Media_PlaybackMode::Default, 0);
        expect_byte(Media_PlaybackMode::Live, 1);
        expect_refused::<Media_PlaybackMode>(2);

        expect_byte(PlaybackState::Starting, 0);
        expect_byte(PlaybackState::Buffering, 1);
        expect_byte(PlaybackState::Playing, 2);
        expect_byte(PlaybackState::Paused, 3);
        expect_byte(PlaybackState::Suspended, 4);
        expect_byte(PlaybackState::Seeking, 5);
        expect_byte(PlaybackState::Ended, 6);
        expect_byte(PlaybackState::BeginningSeek, 7);
        expect_refused::<Media_PlaybackState>(8);

        expect_byte(AvailableData::None, 0);
        expect_byte(AvailableData::Current, 1);
        expect_byte(AvailableData::Future, 2);
        expect_refused::<Media_AvailableData>(3);

        expect_byte(Media_DecodeIntent::Reference, 0);
        expect_byte(Media_DecodeIntent::Output, 1);
        expect_refused::<Media_DecodeIntent>(2);

        expect_byte(Media_DecoderSearch::FromIndexOnward, 0);
        expect_byte(Media_DecoderSearch::OnlyAtIndex, 1);
        expect_refused::<Media_DecoderSearch>(2);
    }

    // The flags are an enum class over u8 whose enumerators are combined, so every byte is a value of it.
    #[test]
    fn frame_flags_go_as_their_bits() {
        expect_byte(FrameFlags::None, 0);
        expect_byte(FrameFlags::Keyframe, 1);
        expect_byte(FrameFlags::AlphaIsCodedBesidePictures, 2);
        expect_byte(FrameFlags::Keyframe | FrameFlags::AlphaIsCodedBesidePictures, 3);
        expect_byte(FrameFlags::from_underlying(0x80), 0x80);
    }

    #[test]
    fn a_checkpoint_goes_as_its_number() {
        let checkpoint: Media_PipelineCheckpoint = 0x0102_0304_0506_0708;
        let mut encoder = Encoder::new();
        encoder.encode(&checkpoint).unwrap();
        assert_eq!(encoder.finish().0, 0x0102_0304_0506_0708u64.to_ne_bytes());
    }
}
