//! Web Audio, by way of the `web-audio-api` crate: only the nodes that games
//! and the SDK use. `audio.js` puts the browser's classes over these.

use rquickjs::{Ctx, Exception, Function, Object, Result, TypedArray, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Cursor;
use std::rc::Rc;
use web_audio_api::context::{AudioContext, AudioContextOptions, BaseAudioContext};
use web_audio_api::node::{
    AudioBufferSourceNode, AudioDestinationNode, AudioNode, AudioScheduledSourceNode,
    BiquadFilterNode, BiquadFilterType, GainNode, OscillatorNode, OscillatorType,
};
use web_audio_api::{AudioBuffer, AudioParam};

enum Node {
    Destination(AudioDestinationNode),
    Gain(GainNode),
    Oscillator(OscillatorNode),
    Filter(BiquadFilterNode),
    Source(AudioBufferSourceNode),
}

impl Node {
    fn connectable(&self) -> &dyn AudioNode {
        match self {
            Node::Destination(node) => node,
            Node::Gain(node) => node,
            Node::Oscillator(node) => node,
            Node::Filter(node) => node,
            Node::Source(node) => node,
        }
    }

    fn param(&self, name: &str) -> Option<&AudioParam> {
        Some(match (self, name) {
            (Node::Gain(node), "gain") => node.gain(),
            (Node::Oscillator(node), "frequency") => node.frequency(),
            (Node::Oscillator(node), "detune") => node.detune(),
            (Node::Filter(node), "frequency") => node.frequency(),
            (Node::Filter(node), "detune") => node.detune(),
            (Node::Filter(node), "Q") => node.q(),
            (Node::Filter(node), "gain") => node.gain(),
            (Node::Source(node), "playbackRate") => node.playback_rate(),
            (Node::Source(node), "detune") => node.detune(),
            _ => return None,
        })
    }
}

/// The context and what has been made in it. Nodes and sounds are numbered;
/// node 0 is the output.
#[derive(Default)]
struct Audio {
    context: Option<AudioContext>,
    nodes: HashMap<u32, Node>,
    buffers: HashMap<u32, AudioBuffer>,
    next: u32,
}

impl Audio {
    fn keep(&mut self, node: Node) -> u32 {
        self.next += 1;
        self.nodes.insert(self.next, node);
        self.next
    }

    fn keep_buffer(&mut self, buffer: AudioBuffer) -> u32 {
        self.next += 1;
        self.buffers.insert(self.next, buffer);
        self.next
    }
}

/// Opens the default output, or none when `mute` or there is nothing to play on.
fn open(mute: bool) -> AudioContext {
    let silent = || AudioContextOptions {
        sink_id: "none".into(),
        ..Default::default()
    };
    let options = if mute { silent() } else { Default::default() };
    AudioContext::try_new(options).unwrap_or_else(|error| {
        eprintln!("warning: no sound, since the output could not be opened: {error}");
        AudioContext::new(silent())
    })
}

pub fn install<'js>(ctx: &Ctx<'js>, host: &Object<'js>, mute: bool) -> Result<()> {
    let audio = Rc::new(RefCell::new(Audio::default()));
    macro_rules! function {
        ($name:literal, |$audio:ident $(, $arg:ident: $type:ty)*| -> $out:ty $body:block) => {{
            let shared = audio.clone();
            host.set(
                $name,
                Function::new(ctx.clone(), move |$($arg: $type),*| -> $out {
                    #[allow(unused_mut)]
                    let mut $audio = shared.borrow_mut();
                    $body
                })?,
            )?;
        }};
    }

    // Starts the context, and says how fast it runs.
    function!("audioOpen", |audio| -> f32 {
        if audio.context.is_none() {
            let context = open(mute);
            let output = Node::Destination(context.destination());
            audio.nodes.insert(0, output);
            audio.context = Some(context);
        }
        audio.context.as_ref().map_or(0.0, |c| c.sample_rate())
    });
    function!("audioTime", |audio| -> f64 {
        audio.context.as_ref().map_or(0.0, |c| c.current_time())
    });
    function!("audioNode", |audio, kind: String| -> u32 {
        let Some(context) = &audio.context else {
            return 0;
        };
        let node = match kind.as_str() {
            "gain" => Node::Gain(context.create_gain()),
            "oscillator" => Node::Oscillator(context.create_oscillator()),
            "filter" => Node::Filter(context.create_biquad_filter()),
            _ => Node::Source(context.create_buffer_source()),
        };
        audio.keep(node)
    });
    function!("audioConnect", |audio, from: u32, to: u32| -> () {
        if let (Some(from), Some(to)) = (audio.nodes.get(&from), audio.nodes.get(&to)) {
            from.connectable().connect(to.connectable());
        }
    });
    function!("audioDisconnect", |audio, node: u32| -> () {
        if let Some(node) = audio.nodes.get(&node) {
            node.connectable().disconnect();
        }
    });
    // Does `method` to a parameter, and returns its value.
    function!("audioParam", |audio,
                             node: u32,
                             name: String,
                             method: String,
                             value: f32,
                             time: f64,
                             constant: f64|
     -> f32 {
        let Some(param) = audio.nodes.get(&node).and_then(|n| n.param(&name)) else {
            return 0.0;
        };
        match method.as_str() {
            "value" => param.set_value(value),
            "setValueAtTime" => param.set_value_at_time(value, time),
            "linearRampToValueAtTime" => param.linear_ramp_to_value_at_time(value, time),
            "exponentialRampToValueAtTime" => param.exponential_ramp_to_value_at_time(value, time),
            "setTargetAtTime" => param.set_target_at_time(value, time, constant),
            "cancelScheduledValues" => param.cancel_scheduled_values(time),
            _ => param,
        };
        param.value()
    });
    function!("audioType", |audio, node: u32, kind: String| -> () {
        match audio.nodes.get_mut(&node) {
            Some(Node::Oscillator(node)) => node.set_type(match kind.as_str() {
                "square" => OscillatorType::Square,
                "sawtooth" => OscillatorType::Sawtooth,
                "triangle" => OscillatorType::Triangle,
                _ => OscillatorType::Sine,
            }),
            Some(Node::Filter(node)) => node.set_type(match kind.as_str() {
                "highpass" => BiquadFilterType::Highpass,
                "bandpass" => BiquadFilterType::Bandpass,
                "notch" => BiquadFilterType::Notch,
                "allpass" => BiquadFilterType::Allpass,
                "peaking" => BiquadFilterType::Peaking,
                "lowshelf" => BiquadFilterType::Lowshelf,
                "highshelf" => BiquadFilterType::Highshelf,
                _ => BiquadFilterType::Lowpass,
            }),
            _ => {}
        }
    });
    function!("audioSource", |audio,
                              node: u32,
                              buffer: u32,
                              looping: bool|
     -> () {
        let buffer = audio.buffers.get(&buffer).cloned();
        if let Some(Node::Source(source)) = audio.nodes.get_mut(&node) {
            source.set_loop(looping);
            if let Some(buffer) = buffer {
                source.set_buffer(buffer);
            }
        }
    });
    function!("audioStart", |audio,
                             node: u32,
                             when: f64,
                             offset: f64|
     -> () {
        match audio.nodes.get_mut(&node) {
            Some(Node::Oscillator(node)) => node.start_at(when),
            Some(Node::Source(node)) => node.start_at_with_offset(when, offset),
            _ => {}
        }
    });
    function!("audioStop", |audio, node: u32, when: f64| -> () {
        match audio.nodes.get_mut(&node) {
            Some(Node::Oscillator(node)) => node.stop_at(when),
            Some(Node::Source(node)) => node.stop_at(when),
            _ => {}
        }
    });
    // What was made still plays to its end once forgotten, as in a browser.
    function!("audioFree", |audio, id: u32| -> () {
        audio.nodes.remove(&id);
        audio.buffers.remove(&id);
    });

    let shared = audio.clone();
    host.set(
        "audioBuffer",
        Function::new(
            ctx.clone(),
            move |channels: Vec<TypedArray<'js, f32>>, rate: f32| -> u32 {
                let samples = channels
                    .iter()
                    // SAFETY: copied before any JavaScript runs again.
                    .map(|c| unsafe { c.as_bytes() }.unwrap_or_default())
                    .map(bytemuck::pod_collect_to_vec)
                    .collect();
                shared
                    .borrow_mut()
                    .keep_buffer(AudioBuffer::from(samples, rate))
            },
        )?,
    )?;
    let shared = audio.clone();
    host.set(
        "audioDecode",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>, bytes: TypedArray<'js, u8>| -> Result<Object<'js>> {
                // SAFETY: copied before any JavaScript runs again.
                let mut bytes = unsafe { bytes.as_bytes() }.unwrap_or_default().to_vec();
                crate::mp4::repair(&mut bytes);
                let mut audio = shared.borrow_mut();
                let context = audio
                    .context
                    .as_ref()
                    .ok_or_else(|| Exception::throw_message(&ctx, "there is no audio context"))?;
                let buffer = context
                    .decode_audio_data_sync(Cursor::new(bytes))
                    .map_err(|error| Exception::throw_message(&ctx, &error.to_string()))?;
                let object = Object::new(ctx.clone())?;
                object.set("length", buffer.length() as u32)?;
                object.set("numberOfChannels", buffer.number_of_channels() as u32)?;
                object.set("sampleRate", buffer.sample_rate())?;
                object.set("handle", audio.keep_buffer(buffer))?;
                Ok(object)
            },
        )?,
    )?;
    let shared = audio;
    host.set(
        "audioChannel",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>, buffer: u32, channel: usize| -> Result<Value<'js>> {
                let audio = shared.borrow();
                let samples = audio
                    .buffers
                    .get(&buffer)
                    .filter(|b| channel < b.number_of_channels())
                    .ok_or_else(|| Exception::throw_message(&ctx, "there is no such channel"))?
                    .get_channel_data(channel);
                Ok(TypedArray::new_copy(ctx.clone(), samples)?.into_value())
            },
        )?,
    )?;
    Ok(())
}
