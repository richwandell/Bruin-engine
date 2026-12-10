// The part of Web Audio that games and the SDK use, over the calls in audio.rs.
(() => {
  const host = globalThis.__host;

  // A node or sound no longer held here is let go of there too.
  const forgotten = new FinalizationRegistry((handle) => host.audioFree(handle));
  const track = (object) => {
    forgotten.register(object, object.handle);
    return object;
  };

  class AudioParam {
    constructor(node, name, value) {
      this.node = node;
      this.name = name;
      this.current = value;
    }
    #do(method, value = 0, time = 0, constant = 0) {
      this.current = host.audioParam(this.node.handle, this.name, method, value, time, constant);
      return this;
    }
    get value() {
      return this.#do("read").current;
    }
    set value(value) {
      this.#do("value", value);
    }
    setValueAtTime(value, time) {
      return this.#do("setValueAtTime", value, time);
    }
    linearRampToValueAtTime(value, time) {
      return this.#do("linearRampToValueAtTime", value, time);
    }
    exponentialRampToValueAtTime(value, time) {
      return this.#do("exponentialRampToValueAtTime", value, time);
    }
    setTargetAtTime(value, time, constant) {
      return this.#do("setTargetAtTime", value, time, constant);
    }
    cancelScheduledValues(time) {
      return this.#do("cancelScheduledValues", 0, time);
    }
  }

  class AudioNode {
    constructor(context, handle) {
      this.context = context;
      this.handle = handle;
    }
    connect(to) {
      host.audioConnect(this.handle, to.handle);
      return to;
    }
    disconnect() {
      host.audioDisconnect(this.handle);
    }
  }

  const make = (context, kind, params) => {
    const node = track(new AudioNode(context, host.audioNode(kind)));
    for (const [name, value] of Object.entries(params)) {
      node[name] = new AudioParam(node, name, value);
    }
    return node;
  };
  const typed = (node, first) => {
    let type = first;
    Object.defineProperty(node, "type", {
      get: () => type,
      set: (value) => {
        type = value;
        host.audioType(node.handle, value);
      },
    });
    return node;
  };
  const scheduled = (node) => {
    node.start = (when = 0, offset = 0) => host.audioStart(node.handle, when, offset);
    node.stop = (when = 0) => host.audioStop(node.handle, when);
    return node;
  };

  class AudioBuffer {
    #channels = [];
    #handle;
    constructor({ length, numberOfChannels = 1, sampleRate }, handle) {
      Object.assign(this, { length, numberOfChannels, sampleRate });
      this.duration = length / sampleRate;
      this.#handle = handle;
    }
    getChannelData(channel) {
      return (this.#channels[channel] ??=
        this.#handle === undefined
          ? new Float32Array(this.length)
          : host.audioChannel(this.#handle, channel));
    }
    // The samples are taken when the sound is first played, as in a browser.
    get handle() {
      if (this.#handle === undefined) {
        const channels = Array.from({ length: this.numberOfChannels }, (_, i) =>
          this.getChannelData(i));
        this.#handle = host.audioBuffer(channels, this.sampleRate);
        forgotten.register(this, this.#handle);
      }
      return this.#handle;
    }
  }

  globalThis.AudioContext = class AudioContext extends EventTarget {
    // Sound needs no click first here.
    state = "running";
    constructor() {
      super();
      this.sampleRate = host.audioOpen();
      this.destination = new AudioNode(this, 0);
    }
    get currentTime() {
      return host.audioTime();
    }
    createGain() {
      return make(this, "gain", { gain: 1 });
    }
    createOscillator() {
      const node = make(this, "oscillator", { frequency: 440, detune: 0 });
      return scheduled(typed(node, "sine"));
    }
    createBiquadFilter() {
      const node = make(this, "filter", { frequency: 350, detune: 0, Q: 1, gain: 0 });
      return typed(node, "lowpass");
    }
    createBufferSource() {
      const node = make(this, "source", { playbackRate: 1, detune: 0 });
      let buffer = null;
      let loop = false;
      let given = false;
      Object.defineProperties(node, {
        buffer: {
          get: () => buffer,
          set: (value) => {
            buffer = value;
          },
        },
        loop: {
          get: () => loop,
          set: (value) => {
            loop = value;
            if (given) host.audioSource(node.handle, 0, loop);
          },
        },
      });
      scheduled(node);
      const start = node.start;
      node.start = (when, offset) => {
        host.audioSource(node.handle, buffer?.handle ?? 0, loop);
        given = true;
        start(when, offset);
      };
      return node;
    }
    createBuffer(numberOfChannels, length, sampleRate) {
      return new AudioBuffer({ numberOfChannels, length, sampleRate });
    }
    async decodeAudioData(data) {
      const { handle, ...shape } = host.audioDecode(new Uint8Array(data));
      const buffer = new AudioBuffer(shape, handle);
      forgotten.register(buffer, handle);
      return buffer;
    }
    async resume() {}
    async close() {}
  };
})();
