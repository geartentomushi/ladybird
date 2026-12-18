/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use crate::connection_from_client::ClientConnection;
use crate::ipc_types::media_client::messages;
use ak::time::Duration;
use libmedia_rust::codec_parameters::ParsedCodec;
use libmedia_rust::coded_frame::CodedFrame;
use libmedia_rust::decoder_capabilities::{CodecQuery, DecoderCapabilities};
use libmedia_rust::decoder_error::{DecoderError, DecoderErrorCategory, DecoderErrorOr};
use libmedia_rust::frame_flags::FrameFlags;
use libmedia_rust::video_decoder::{DecodeIntent, VideoDecoder};
use libmedia_rust::video_decoder_registry::{
    DecoderSearch, create_video_decoder_in_set, video_decoder_set_capabilities,
};
use libmediadecoders_rust::decoder_registrations::{ffmpeg_video_decoders, platform_software_video_decoders};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

pub(crate) const MAX_PER_CLIENT: usize = 16;
const MAX_PER_PROCESS: usize = 64;
const MAX_PENDING_CHUNKS: usize = 16;
const MAX_PENDING_BYTES: usize = 32 * 1024 * 1024;
static LIVE_DECODERS: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn capabilities(codec: &ParsedCodec) -> Option<DecoderCapabilities> {
    let query = CodecQuery::new(codec);
    [platform_software_video_decoders(), ffmpeg_video_decoders()]
        .into_iter()
        .find_map(|set| video_decoder_set_capabilities(set, &query))
}

fn create_decoder(
    codec: &ParsedCodec,
    description: &[u8],
    signals: &Arc<Signals>,
) -> DecoderErrorOr<Box<dyn VideoDecoder>> {
    let query = CodecQuery::new(codec);
    for set in [platform_software_video_decoders(), ffmpeg_video_decoders()] {
        match create_video_decoder_in_set(set, &query, description, 0, DecoderSearch::FromIndexOnward) {
            Ok(result) => {
                let mut decoder = result.decoder;
                let ready = signals.clone();
                decoder.set_decode_completed_callback(Some(Box::new(move |_| ready.notify(false))));
                let freed = signals.clone();
                decoder.set_storage_freed_callback(Some(Box::new(move || freed.notify(true))));
                return Ok(decoder);
            }
            Err(error) if error.category() == DecoderErrorCategory::NotImplemented => {}
            Err(error) => return Err(error),
        }
    }
    Err(DecoderError::with_description(
        DecoderErrorCategory::NotImplemented,
        "The codec string is not supported",
    ))
}

pub(crate) enum Command {
    Decode {
        is_key: bool,
        timestamp: i64,
        duration: Option<u64>,
        data: Vec<u8>,
    },
    Flush(u64),
}

#[derive(Default)]
struct State {
    commands: VecDeque<Command>,
    pending_chunks: usize,
    pending_bytes: usize,
    stopped: bool,
    complete: bool,
    storage_freed: bool,
}

#[derive(Default)]
struct Signals {
    state: Mutex<State>,
    wake: Condvar,
}

impl Signals {
    fn notify(&self, storage_freed: bool) {
        let mut state = self.state.lock().unwrap();
        if storage_freed {
            state.storage_freed = true;
        } else {
            state.complete = true;
        }
        self.wake.notify_one();
    }
}

pub(crate) struct Worker(Arc<Signals>);

impl Worker {
    pub(crate) fn start(
        codec: ParsedCodec,
        description: Vec<u8>,
        connection: Arc<ClientConnection>,
        decoder_id: u64,
    ) -> DecoderErrorOr<Self> {
        let too_many =
            || DecoderError::with_description(DecoderErrorCategory::Memory, "Too many video decoders are open");
        LIVE_DECODERS
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                count.checked_add(1).filter(|&next| next <= MAX_PER_PROCESS)
            })
            .map_err(|_| too_many())?;
        let signals = Arc::new(Signals::default());
        let thread_signals = signals.clone();
        let started = std::thread::Builder::new()
            .name("WebCodecsDecode".to_owned())
            .spawn(move || {
                let result = run(&thread_signals, codec, description, &connection, decoder_id);
                if let Err(error) = result {
                    let _ = connection.post(messages::WebcodecsVideoDecoderFailed { decoder_id, error });
                }
                let mut state = thread_signals.state.lock().unwrap();
                state.stopped = true;
                state.commands.clear();
                LIVE_DECODERS.fetch_sub(1, Ordering::Relaxed);
            });
        if started.is_err() {
            LIVE_DECODERS.fetch_sub(1, Ordering::Relaxed);
            return Err(too_many());
        }
        Ok(Self(signals))
    }

    pub(crate) fn enqueue(&self, command: Command) -> bool {
        let mut state = self.0.state.lock().unwrap();
        if state.stopped {
            return true;
        }
        if let Command::Decode { data, .. } = &command {
            if state.pending_chunks != 0
                && (state.pending_chunks >= MAX_PENDING_CHUNKS
                    || data.len() > MAX_PENDING_BYTES.saturating_sub(state.pending_bytes))
            {
                return false;
            }
            state.pending_bytes = state.pending_bytes.checked_add(data.len()).expect("queued bytes fit");
            state.pending_chunks = state.pending_chunks.checked_add(1).expect("queued chunks fit");
        }
        state.commands.push_back(command);
        self.0.wake.notify_one();
        true
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        state.stopped = true;
        state.commands.clear();
        self.0.wake.notify_one();
    }
}

fn run(
    signals: &Arc<Signals>,
    codec: ParsedCodec,
    description: Vec<u8>,
    connection: &ClientConnection,
    decoder_id: u64,
) -> DecoderErrorOr<()> {
    let mut decoder = None;
    let mut durations = HashMap::new();
    loop {
        let command = {
            let state = signals.state.lock().unwrap();
            let mut state = signals
                .wake
                .wait_while(state, |state| !state.stopped && state.commands.is_empty())
                .unwrap();
            if state.stopped {
                return Ok(());
            }
            let command = state.commands.pop_front().unwrap();
            if let Command::Decode { data, .. } = &command {
                state.pending_chunks = state.pending_chunks.checked_sub(1).expect("the chunk was queued");
                state.pending_bytes = state
                    .pending_bytes
                    .checked_sub(data.len())
                    .expect("the bytes were queued");
            }
            command
        };
        match command {
            Command::Decode {
                is_key,
                timestamp,
                duration,
                data,
            } => {
                let _ = connection.post(messages::WebcodecsVideoDecoderChunkDequeued { decoder_id });
                let first_chunk = decoder.is_none();
                if first_chunk {
                    decoder = Some(create_decoder(&codec, &description, signals)?);
                }
                let decoder = decoder.as_mut().unwrap();
                durations
                    .entry(timestamp)
                    .or_insert_with(VecDeque::new)
                    .push_back(duration);
                let time = Duration::from_microseconds(timestamp);
                let frame = CodedFrame::new(
                    codec.codec_id(),
                    time,
                    time,
                    Duration::from_microseconds(duration.unwrap_or(0).min(i64::MAX as u64) as i64),
                    if is_key { FrameFlags::Keyframe } else { FrameFlags::None },
                    data.into_boxed_slice(),
                    first_chunk.then(|| description.clone().into_boxed_slice()),
                );
                signals.state.lock().unwrap().complete = false;
                decoder.receive_coded_data(&frame, DecodeIntent::Output)?;
                drain(decoder.as_mut(), signals, &mut durations, connection, decoder_id, false)?;
            }
            Command::Flush(flush_id) => {
                if let Some(mut decoder) = decoder.take() {
                    decoder.signal_end_of_stream();
                    drain(decoder.as_mut(), signals, &mut durations, connection, decoder_id, true)?;
                }
                durations.clear();
                let _ = connection.post(messages::WebcodecsVideoDecoderFlushed { decoder_id, flush_id });
            }
        }
    }
}

fn drain(
    decoder: &mut dyn VideoDecoder,
    signals: &Signals,
    durations: &mut HashMap<i64, VecDeque<Option<u64>>>,
    connection: &ClientConnection,
    decoder_id: u64,
    until_end: bool,
) -> DecoderErrorOr<()> {
    loop {
        if signals.state.lock().unwrap().stopped {
            return Ok(());
        }
        match decoder.take_next_output(&Default::default(), None) {
            Ok(frame) => {
                let timestamp = frame.timestamp().to_microseconds();
                let duration = durations.get_mut(&timestamp).and_then(VecDeque::pop_front).flatten();
                if durations.get(&timestamp).is_some_and(VecDeque::is_empty) {
                    durations.remove(&timestamp);
                }
                let bitmap = libmediadecoders_rust::ffi::read_frame_as_shareable_bitmap(&frame).ok_or_else(|| {
                    DecoderError::with_description(DecoderErrorCategory::Memory, "Unable to share a decoded frame")
                })?;
                let _ = connection.post(messages::WebcodecsVideoFrameDecoded {
                    decoder_id,
                    timestamp,
                    duration,
                    bitmap: Some(bitmap),
                });
            }
            Err(error) => match error.category() {
                DecoderErrorCategory::EndOfStream => return Ok(()),
                DecoderErrorCategory::NeedsMoreInput if !until_end && !decoder.has_any_decode_in_progress() => {
                    return Ok(());
                }
                DecoderErrorCategory::NeedsMoreInput | DecoderErrorCategory::TryAgain => {
                    let storage = error.category() == DecoderErrorCategory::TryAgain;
                    let flag = |state: &State| if storage { state.storage_freed } else { state.complete };
                    let state = signals.state.lock().unwrap();
                    let (mut state, timeout) = signals
                        .wake
                        .wait_timeout_while(state, std::time::Duration::from_secs(5), |state| {
                            !state.stopped && !flag(state)
                        })
                        .unwrap();
                    if timeout.timed_out() && !flag(&state) {
                        return Err(DecoderError::with_description(
                            DecoderErrorCategory::Unknown,
                            "The video decoder stopped responding",
                        ));
                    }
                    if storage {
                        state.storage_freed = false;
                    } else {
                        state.complete = false;
                    }
                }
                _ => return Err(error),
            },
        }
    }
}
