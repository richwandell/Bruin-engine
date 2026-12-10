#!/usr/bin/env swift
// Records the audio the Mac is playing (system audio, not the microphone).
//
//   ./scripts/record-audio.swift                 records to recordings/audio-<date>.m4a
//   ./scripts/record-audio.swift take.wav        records to the given .m4a or .wav file
//
// Press Enter or Ctrl+C to stop. Needs macOS 13 or later, and permission for
// your terminal under System Settings > Privacy & Security >
// Screen & System Audio Recording.

import AVFoundation
import CoreGraphics
import ScreenCaptureKit

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(1)
}

final class Recorder: NSObject, SCStreamOutput, SCStreamDelegate {
    let url: URL
    // Samples arrive on this queue, and the file is only touched on it.
    let queue = DispatchQueue(label: "record-audio")
    private var file: AVAudioFile?
    private var stream: SCStream?
    private var finished = false
    private(set) var frames: AVAudioFramePosition = 0
    private(set) var peak: Float = 0

    init(url: URL) { self.url = url }

    func start() async throws {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
        guard let display = content.displays.first else { fail("No display found.") }

        let config = SCStreamConfiguration()
        config.capturesAudio = true
        config.sampleRate = 48_000
        config.channelCount = 2
        config.excludesCurrentProcessAudio = true
        // ScreenCaptureKit always captures video too: make it as cheap as possible.
        config.width = 2
        config.height = 2
        config.minimumFrameInterval = CMTime(value: 1, timescale: 1)

        let filter = SCContentFilter(display: display, excludingWindows: [])
        let stream = SCStream(filter: filter, configuration: config, delegate: self)
        try stream.addStreamOutput(self, type: .audio, sampleHandlerQueue: queue)
        // Video frames are ignored, but without an output each one logs an error.
        try stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
        try await stream.startCapture()
        self.stream = stream
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .audio, !finished, sampleBuffer.isValid else { return }
        do {
            try sampleBuffer.withAudioBufferList { list, _ in
                guard let description = sampleBuffer.formatDescription?.audioStreamBasicDescription,
                      let format = AVAudioFormat(standardFormatWithSampleRate: description.mSampleRate,
                                                 channels: description.mChannelsPerFrame),
                      let buffer = AVAudioPCMBuffer(pcmFormat: format, bufferListNoCopy: list.unsafePointer)
                else { return }
                if file == nil { file = try open(format) }
                try file?.write(from: buffer)
                frames += AVAudioFramePosition(buffer.frameLength)
                if let channels = buffer.floatChannelData {
                    for channel in 0..<Int(format.channelCount) {
                        for i in 0..<Int(buffer.frameLength) { peak = max(peak, abs(channels[channel][i])) }
                    }
                }
            }
        } catch {
            fail("Could not write \(url.path): \(error.localizedDescription)")
        }
    }

    private func open(_ format: AVAudioFormat) throws -> AVAudioFile {
        var settings: [String: Any] = [
            AVSampleRateKey: format.sampleRate,
            AVNumberOfChannelsKey: format.channelCount,
        ]
        if url.pathExtension.lowercased() == "wav" {
            settings[AVFormatIDKey] = kAudioFormatLinearPCM
            settings[AVLinearPCMBitDepthKey] = 16
            settings[AVLinearPCMIsFloatKey] = false
        } else {
            settings[AVFormatIDKey] = kAudioFormatMPEG4AAC
            settings[AVEncoderBitRateKey] = 192_000
        }
        return try AVAudioFile(forWriting: url, settings: settings,
                               commonFormat: format.commonFormat, interleaved: format.isInterleaved)
    }

    /// Releasing the file is what finishes writing it.
    func close() {
        queue.sync {
            finished = true
            file = nil
        }
    }

    func stop() async {
        try? await stream?.stopCapture()
        close()
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        close()
        fail("Recording stopped: \(error.localizedDescription)\nSaved what there was to \(url.path)")
    }
}

let arguments = Array(CommandLine.arguments.dropFirst())
if arguments.count > 1 || arguments.first?.hasPrefix("-") == true {
    fail("Usage: record-audio.swift [output.m4a | output.wav]")
}

let formatter = DateFormatter()
formatter.dateFormat = "yyyy-MM-dd_HH-mm-ss"
let url: URL
if let path = arguments.first {
    url = URL(fileURLWithPath: path)
    if !["m4a", "wav"].contains(url.pathExtension.lowercased()) { fail("The output file must end in .m4a or .wav") }
    if FileManager.default.fileExists(atPath: url.path) { fail("\(url.path) already exists.") }
} else {
    // recordings/ at the repository root, wherever the script is run from.
    url = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("recordings/audio-\(formatter.string(from: Date())).m4a")
}

let permissionHelp = """
    Your terminal is not allowed to record system audio.
    Open System Settings > Privacy & Security > Screen & System Audio Recording,
    turn on the app you run this from (Terminal, iTerm, VS Code...), then quit
    and reopen that app.
    """
if !CGPreflightScreenCaptureAccess() && !CGRequestScreenCaptureAccess() { fail(permissionHelp) }

do {
    try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
} catch {
    fail("Could not create the output folder: \(error.localizedDescription)")
}

let recorder = Recorder(url: url)

// Stop requests can arrive from several places; the first one wins.
let (stopRequests, requestStop) = AsyncStream.makeStream(of: Void.self)
let signalSources = [SIGINT, SIGTERM, SIGHUP].map { number -> DispatchSourceSignal in
    signal(number, SIG_IGN)
    let source = DispatchSource.makeSignalSource(signal: number, queue: .global())
    source.setEventHandler { requestStop.yield() }
    source.resume()
    return source
}

do {
    try await recorder.start()
} catch {
    fail("Could not start recording: \(error.localizedDescription)\n\n\(permissionHelp)")
}
print("Recording system audio. Press Enter or Ctrl+C to stop.")
fflush(stdout)

Thread.detachNewThread {
    // nil means there is no keyboard to read (stdin is closed): wait for a signal.
    if readLine() != nil { requestStop.yield() }
}

for await _ in stopRequests { break }
await recorder.stop()
withExtendedLifetime(signalSources) {}

if recorder.frames == 0 { fail("No audio was received, so nothing was saved.") }
print(String(format: "Saved %.1f seconds to %@", Double(recorder.frames) / 48_000, url.path))
if recorder.peak == 0 { print("The recording is silent: nothing was playing.") }
