import Accelerate
import AVFoundation
import Foundation
import Photos

/// Renders the open project with the engine and encodes it with AVAssetWriter
/// (H.264 up to 1080p, HEVC above), with the engine's mix as AAC.
struct ExportSettings {
    var resolution = 1080   // short side
    var fps = 30
}

enum ExportError: LocalizedError {
    case empty, writer(String), cancelled, photos
    var errorDescription: String? {
        switch self {
        case .empty: return "There's nothing on the timeline to export yet."
        case .writer(let m): return "The video couldn't be written: \(m)"
        case .cancelled: return "Export cancelled."
        case .photos: return "Liemo can't save to Photos. Allow it in Settings › Privacy › Photos."
        }
    }
}

final class Exporter: @unchecked Sendable {
    private let engine = Core.shared.engine
    private let cancellationLock = NSLock()
    private var cancelled = false

    func cancel() {
        cancellationLock.withLock { cancelled = true }
    }

    private func checkCancellation() throws {
        if cancellationLock.withLock({ cancelled }) { throw ExportError.cancelled }
    }

    /// Writes the movie and returns its file.
    func run(doc: ProjectDoc, settings: ExportSettings, progress: @escaping @Sendable (Double) -> Void) throws -> URL {
        let duration = doc.duration
        guard duration > 0.05 else { throw ExportError.empty }
        let (cw, ch) = (doc.canvas.width, doc.canvas.height)
        let k = Double(settings.resolution) / min(cw, ch)
        let w = Int((cw * k / 2).rounded()) * 2, h = Int((ch * k / 2).rounded()) * 2
        let long = UInt32(max(w, h))

        let url = FileManager.default.temporaryDirectory.appendingPathComponent("Liemo-\(UUID().uuidString).mp4")
        let writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
        defer {
            if writer.status != .completed {
                if writer.status == .writing { writer.cancelWriting() }
                try? FileManager.default.removeItem(at: url)
            }
        }

        func writerError(_ fallback: String) -> ExportError {
            .writer(writer.error?.localizedDescription ?? fallback)
        }
        let hevc = settings.resolution > 1080
        let bitrate = Double(w * h * settings.fps) * (hevc ? 0.07 : 0.1)
        let video = AVAssetWriterInput(mediaType: .video, outputSettings: [
            AVVideoCodecKey: hevc ? AVVideoCodecType.hevc : AVVideoCodecType.h264,
            AVVideoWidthKey: w,
            AVVideoHeightKey: h,
            AVVideoCompressionPropertiesKey: [AVVideoAverageBitRateKey: bitrate, AVVideoExpectedSourceFrameRateKey: settings.fps],
            AVVideoColorPropertiesKey: [
                AVVideoColorPrimariesKey: AVVideoColorPrimaries_ITU_R_709_2,
                AVVideoTransferFunctionKey: AVVideoTransferFunction_ITU_R_709_2,
                AVVideoYCbCrMatrixKey: AVVideoYCbCrMatrix_ITU_R_709_2,
            ],
        ])
        video.expectsMediaDataInRealTime = false
        let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: video, sourcePixelBufferAttributes: [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
            kCVPixelBufferWidthKey as String: w,
            kCVPixelBufferHeightKey as String: h,
        ])
        guard writer.canAdd(video) else { throw writerError("The video settings are unsupported.") }
        writer.add(video)

        let mix = engine.renderAudioRange(start: 0, stop: duration)
        var audio: AVAssetWriterInput?
        if mix.contains(where: { abs($0) > 1e-5 }) {
            let a = AVAssetWriterInput(mediaType: .audio, outputSettings: [
                AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 48000, AVNumberOfChannelsKey: 2, AVEncoderBitRateKey: 192_000,
            ])
            a.expectsMediaDataInRealTime = false
            guard writer.canAdd(a) else { throw writerError("The audio settings are unsupported.") }
            writer.add(a)
            audio = a
        }

        try checkCancellation()
        guard writer.startWriting() else { throw writerError("Could not start encoding.") }
        writer.startSession(atSourceTime: .zero)
        guard let pool = adaptor.pixelBufferPool else { throw writerError("Could not create video buffers.") }

        let frames = Int((duration * Double(settings.fps)).rounded(.up))
        let audioFrames = audio == nil ? 0 : mix.count / 2
        var videoPos = 0
        var audioPos = 0

        var audioFormat: CMAudioFormatDescription?
        if audio != nil {
            var asbd = AudioStreamBasicDescription(
                mSampleRate: 48000, mFormatID: kAudioFormatLinearPCM,
                mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
                mBytesPerPacket: 8, mFramesPerPacket: 1, mBytesPerFrame: 8,
                mChannelsPerFrame: 2, mBitsPerChannel: 32, mReserved: 0
            )
            let status = CMAudioFormatDescriptionCreate(
                allocator: nil, asbd: &asbd, layoutSize: 0, layout: nil,
                magicCookieSize: 0, magicCookie: nil, extensions: nil, formatDescriptionOut: &audioFormat
            )
            guard status == noErr, audioFormat != nil else { throw writerError("Could not prepare audio.") }
        }

        func appendAudio(to input: AVAssetWriterInput, format: CMAudioFormatDescription) throws {
            let count = min(4800, audioFrames - audioPos)
            let bytes = count * 8
            var block: CMBlockBuffer?
            let blockStatus = CMBlockBufferCreateWithMemoryBlock(
                allocator: nil, memoryBlock: nil, blockLength: bytes, blockAllocator: nil,
                customBlockSource: nil, offsetToData: 0, dataLength: bytes,
                flags: kCMBlockBufferAssureMemoryNowFlag, blockBufferOut: &block
            )
            guard blockStatus == noErr, let block else { throw writerError("Could not allocate an audio buffer.") }
            let copyStatus = mix.withUnsafeBytes { raw in
                CMBlockBufferReplaceDataBytes(with: raw.baseAddress! + audioPos * 8, blockBuffer: block,
                                              offsetIntoDestination: 0, dataLength: bytes)
            }
            guard copyStatus == noErr else { throw writerError("Could not fill an audio buffer.") }
            var sample: CMSampleBuffer?
            let sampleStatus = CMAudioSampleBufferCreateReadyWithPacketDescriptions(
                allocator: nil, dataBuffer: block, formatDescription: format, sampleCount: count,
                presentationTimeStamp: CMTime(value: CMTimeValue(audioPos), timescale: 48000),
                packetDescriptions: nil, sampleBufferOut: &sample
            )
            guard sampleStatus == noErr, let sample, input.append(sample) else {
                throw writerError("Could not encode an audio sample at frame \(audioPos).")
            }
            audioPos += count
            if audioPos == audioFrames { input.markAsFinished() }
        }

        func appendVideo() throws {
            let time = CMTime(value: CMTimeValue(videoPos), timescale: CMTimeScale(settings.fps))
            guard let frame = engine.renderFrame(time: time.seconds, max: long) else {
                throw writerError("Could not render video frame \(videoPos + 1).")
            }
            var buffer: CVPixelBuffer?
            guard CVPixelBufferPoolCreatePixelBuffer(nil, pool, &buffer) == kCVReturnSuccess,
                  let buffer else { throw writerError("Could not allocate a video buffer.") }
            copy(frame, into: buffer, w: w, h: h)
            try checkCancellation()
            guard adaptor.append(buffer, withPresentationTime: time) else {
                throw writerError("Could not encode video frame \(videoPos + 1).")
            }
            videoPos += 1
            if videoPos == frames { video.markAsFinished() }
            progress(Double(videoPos) / Double(frames))
        }

        // AVAssetWriter can pause either track until it gets data from the other one.
        // Keep feeding whichever tracks are ready so neither can block the other.
        var lastAppend = DispatchTime.now().uptimeNanoseconds
        while videoPos < frames || audioPos < audioFrames {
            try checkCancellation()
            guard writer.status == .writing else { throw writerError("Encoding stopped.") }
            let previousVideo = videoPos
            let previousAudio = audioPos
            if let audio, let audioFormat, audioPos < audioFrames, audio.isReadyForMoreMediaData {
                try autoreleasepool { try appendAudio(to: audio, format: audioFormat) }
            }
            if videoPos < frames, video.isReadyForMoreMediaData {
                try autoreleasepool { try appendVideo() }
            }
            let now = DispatchTime.now().uptimeNanoseconds
            if previousVideo != videoPos || previousAudio != audioPos {
                lastAppend = now
            } else {
                guard now - lastAppend < 30_000_000_000 else { throw writerError("The encoder stopped accepting samples.") }
                Thread.sleep(forTimeInterval: 0.002)
            }
        }

        try checkCancellation()
        let finished = DispatchSemaphore(value: 0)
        writer.finishWriting { finished.signal() }
        let deadline = DispatchTime.now() + .seconds(120)
        while finished.wait(timeout: .now() + .milliseconds(100)) == .timedOut {
            try checkCancellation()
            guard DispatchTime.now() < deadline else { throw writerError("The encoder timed out while saving the video.") }
        }
        guard writer.status == .completed else { throw writerError("Could not finish saving the video.") }
        return url
    }

    /// The engine's RGBA into the writer's BGRA buffer (scaled if the sizes differ by rounding).
    private func copy(_ f: MediaFrame, into pb: CVPixelBuffer, w: Int, h: Int) {
        CVPixelBufferLockBaseAddress(pb, [])
        defer { CVPixelBufferUnlockBaseAddress(pb, []) }
        var dst = vImage_Buffer(data: CVPixelBufferGetBaseAddress(pb), height: vImagePixelCount(h), width: vImagePixelCount(w), rowBytes: CVPixelBufferGetBytesPerRow(pb))
        var data = f.rgba
        data.withUnsafeMutableBytes { raw in
            var src = vImage_Buffer(data: raw.baseAddress, height: vImagePixelCount(f.height), width: vImagePixelCount(f.width), rowBytes: Int(f.width) * 4)
            let map: [UInt8] = [2, 1, 0, 3]
            if Int(f.width) == w && Int(f.height) == h {
                vImagePermuteChannels_ARGB8888(&src, &dst, map, vImage_Flags(kvImageNoFlags))
            } else {
                vImagePermuteChannels_ARGB8888(&src, &src, map, vImage_Flags(kvImageNoFlags))
                vImageScale_ARGB8888(&src, &dst, nil, vImage_Flags(kvImageHighQualityResampling))
            }
        }
    }

    static func saveToPhotos(_ url: URL) async throws {
        let status = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
        guard status == .authorized || status == .limited else { throw ExportError.photos }
        try await PHPhotoLibrary.shared().performChanges {
            PHAssetCreationRequest.creationRequestForAssetFromVideo(atFileURL: url)
        }
    }
}
