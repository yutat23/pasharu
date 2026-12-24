#import <AVFoundation/AVFoundation.h>
#import "encoder.h"

@interface PasharuVideoWriter : NSObject
@property(nonatomic, strong) AVAssetWriter *writer;
@property(nonatomic, strong) AVAssetWriterInput *input;
@property(nonatomic, strong) AVAssetWriterInput *audio;
@property(nonatomic) CMAudioFormatDescriptionRef pcmFormat;
@property(nonatomic, strong) AVAssetWriterInputPixelBufferAdaptor *adaptor;
@property(nonatomic) size_t width;
@property(nonatomic) size_t height;
@end

@implementation PasharuVideoWriter
- (void)dealloc {
    if (_pcmFormat) CFRelease(_pcmFormat);
}
@end

static int32_t errorCode(NSError *error) {
    return error.code ? (int32_t)error.code : -1;
}

static int32_t addAudio(PasharuVideoWriter *video) {
    AudioStreamBasicDescription format = {
        .mSampleRate = 48000, .mFormatID = kAudioFormatLinearPCM,
        .mFormatFlags = kLinearPCMFormatFlagIsSignedInteger | kLinearPCMFormatFlagIsPacked,
        .mBytesPerPacket = 4, .mFramesPerPacket = 1, .mBytesPerFrame = 4,
        .mChannelsPerFrame = 2, .mBitsPerChannel = 16
    };
    CMAudioFormatDescriptionRef description = NULL;
    OSStatus status = CMAudioFormatDescriptionCreate(NULL, &format, 0, NULL, 0, NULL, NULL, &description);
    if (status) return status;
    video.pcmFormat = description;
    video.audio = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeAudio
        outputSettings:@{AVFormatIDKey: @(kAudioFormatMPEG4AAC),
                         AVNumberOfChannelsKey: @2, AVSampleRateKey: @48000,
                         AVEncoderBitRateKey: @128000}
        sourceFormatHint:description];
    video.audio.expectsMediaDataInRealTime = YES;
    if (![video.writer canAddInput:video.audio]) return -8;
    [video.writer addInput:video.audio];
    return 0;
}

int32_t pasharu_video_open(const uint16_t *path, uint32_t length, uint32_t width,
                           uint32_t height, uint32_t fps, uint32_t bitrate, int32_t audio, void **out) {
    @autoreleasepool {
        @try {
            NSString *name = [[NSString alloc] initWithCharacters:path length:length];
            NSError *error = nil;
            PasharuVideoWriter *video = [PasharuVideoWriter new];
            video.width = width;
            video.height = height;
            video.writer = [[AVAssetWriter alloc] initWithURL:[NSURL fileURLWithPath:name]
                                                     fileType:AVFileTypeMPEG4 error:&error];
            if (!video.writer) return errorCode(error);
            NSDictionary *settings = @{
                AVVideoCodecKey: AVVideoCodecTypeH264, AVVideoWidthKey: @(width),
                AVVideoHeightKey: @(height),
                AVVideoColorPropertiesKey: @{
                    AVVideoColorPrimariesKey: AVVideoColorPrimaries_ITU_R_709_2,
                    AVVideoTransferFunctionKey: AVVideoTransferFunction_ITU_R_709_2,
                    AVVideoYCbCrMatrixKey: AVVideoYCbCrMatrix_ITU_R_709_2
                },
                AVVideoCompressionPropertiesKey: @{
                    AVVideoAverageBitRateKey: @(bitrate),
                    AVVideoExpectedSourceFrameRateKey: @(fps),
                    AVVideoMaxKeyFrameIntervalKey: @(2 * fps),
                    AVVideoAllowFrameReorderingKey: @NO
                }
            };
            video.input = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeVideo
                                                            outputSettings:settings];
            video.input.expectsMediaDataInRealTime = YES;
            video.input.mediaTimeScale = 60000;
            video.adaptor = [AVAssetWriterInputPixelBufferAdaptor
                assetWriterInputPixelBufferAdaptorWithAssetWriterInput:video.input
                sourcePixelBufferAttributes:@{
                    (NSString *)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA),
                    (NSString *)kCVPixelBufferWidthKey: @(width),
                    (NSString *)kCVPixelBufferHeightKey: @(height)
                }];
            if (![video.writer canAddInput:video.input]) return -2;
            [video.writer addInput:video.input];
            if (audio) {
                int32_t result = addAudio(video);
                if (result) return result;
            }
            if (![video.writer startWriting]) return errorCode(video.writer.error);
            [video.writer startSessionAtSourceTime:kCMTimeZero];
            *out = (__bridge_retained void *)video;
            return 0;
        } @catch (NSException *exception) {
            return -3;
        }
    }
}

// エンコーダが遅れたときも無限にバッファを積まない。
static int32_t waitForInput(AVAssetWriter *writer, AVAssetWriterInput *input) {
    for (int i = 0; !input.readyForMoreMediaData; ++i) {
        if (i >= 400 || writer.status != AVAssetWriterStatusWriting) return errorCode(writer.error);
        [NSThread sleepForTimeInterval:0.005];
    }
    return 0;
}

int32_t pasharu_audio_write(void *handle, const int16_t *pcm, int64_t position, uint32_t frames) {
    @autoreleasepool {
        PasharuVideoWriter *video = (__bridge PasharuVideoWriter *)handle;
        CMBlockBufferRef buffer = NULL;
        CMSampleBufferRef sample = NULL;
        @try {
            if (!video.audio || !frames || frames > 48000) return -9;
            int32_t result = waitForInput(video.writer, video.audio);
            if (result) return result;
            size_t bytes = frames * 4;
            OSStatus status = CMBlockBufferCreateWithMemoryBlock(NULL, NULL, bytes, NULL, NULL,
                                                                  0, bytes, 0, &buffer);
            if (status) return status;
            status = CMBlockBufferReplaceDataBytes(pcm, buffer, 0, bytes);
            if (status) return status;
            status = CMAudioSampleBufferCreateReadyWithPacketDescriptions(NULL, buffer, video.pcmFormat,
                frames, CMTimeMake(position, 48000), NULL, &sample);
            if (status) return status;
            return [video.audio appendSampleBuffer:sample] ? 0 : errorCode(video.writer.error);
        } @catch (NSException *exception) {
            return -10;
        } @finally {
            if (sample) CFRelease(sample);
            if (buffer) CFRelease(buffer);
        }
    }
}

int32_t pasharu_video_write(void *handle, const uint8_t *rgba, int64_t pts, int64_t duration) {
    @autoreleasepool {
        PasharuVideoWriter *video = (__bridge PasharuVideoWriter *)handle;
        CVPixelBufferRef pixels = NULL;
        CMVideoFormatDescriptionRef format = NULL;
        CMSampleBufferRef sample = NULL;
        @try {
            int32_t result = waitForInput(video.writer, video.input);
            if (result) return result;
            CVPixelBufferPoolRef pool = video.adaptor.pixelBufferPool;
            if (!pool) return -4;
            CVReturn rc = CVPixelBufferPoolCreatePixelBuffer(NULL, pool, &pixels);
            if (rc != kCVReturnSuccess) return rc;
            rc = CVPixelBufferLockBaseAddress(pixels, 0);
            if (rc != kCVReturnSuccess) return rc;
            uint8_t *dst = CVPixelBufferGetBaseAddress(pixels);
            size_t stride = CVPixelBufferGetBytesPerRow(pixels);
            const size_t width = video.width, height = video.height;
            for (size_t y = 0; y < height; ++y) {
                uint8_t *row = dst + y * stride;
                for (size_t x = 0; x < width * 4; x += 4) {
                    row[x] = rgba[x + 2];
                    row[x + 1] = rgba[x + 1];
                    row[x + 2] = rgba[x];
                    row[x + 3] = 255;
                }
                rgba += width * 4;
            }
            CVPixelBufferUnlockBaseAddress(pixels, 0);
            // 最終フレームが長い場合にも、停止時刻までの長さをサンプル自体に記録する。
            CMSampleTimingInfo timing = {
                CMTimeMake(duration, 10000000), CMTimeMake(pts, 10000000), kCMTimeInvalid
            };
            OSStatus status = CMVideoFormatDescriptionCreateForImageBuffer(NULL, pixels, &format);
            if (status) return status;
            status = CMSampleBufferCreateReadyWithImageBuffer(NULL, pixels, format, &timing, &sample);
            if (status) return status;
            BOOL written = [video.input appendSampleBuffer:sample];
            return written ? 0 : errorCode(video.writer.error);
        } @catch (NSException *exception) {
            return -5;
        } @finally {
            if (sample) CFRelease(sample);
            if (format) CFRelease(format);
            if (pixels) CVPixelBufferRelease(pixels);
        }
    }
}

int32_t pasharu_video_finish(void *handle, int64_t end) {
    @autoreleasepool {
        @try {
            PasharuVideoWriter *video = (__bridge PasharuVideoWriter *)handle;
            [video.writer endSessionAtSourceTime:CMTimeMake(end, 10000000)];
            [video.input markAsFinished];
            [video.audio markAsFinished];
            dispatch_semaphore_t done = dispatch_semaphore_create(0);
            [video.writer finishWritingWithCompletionHandler:^{ dispatch_semaphore_signal(done); }];
            if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 30 * NSEC_PER_SEC))) {
                return -6;
            }
            return video.writer.status == AVAssetWriterStatusCompleted ? 0 : errorCode(video.writer.error);
        } @catch (NSException *exception) {
            return -7;
        }
    }
}

void pasharu_video_close(void *handle) {
    @autoreleasepool {
        PasharuVideoWriter *video = (__bridge_transfer PasharuVideoWriter *)handle;
        if (video.writer.status == AVAssetWriterStatusWriting) [video.writer cancelWriting];
    }
}
