#import <AVFoundation/AVFoundation.h>
#import "reader.h"

@interface PasharuTrackReader : NSObject
@property(nonatomic, strong) AVAssetReader *reader;
@property(nonatomic, strong) AVAssetReaderTrackOutput *output;
@end

@implementation PasharuTrackReader
- (void)dealloc {
    if (_reader.status == AVAssetReaderStatusReading) [_reader cancelReading];
}
@end

@interface PasharuVideoReader : PasharuTrackReader
@property(nonatomic) size_t width;
@property(nonatomic) size_t height;
@end

@implementation PasharuVideoReader
@end

static int32_t failure(NSError *error) {
    return error.code < 0 ? (int32_t)error.code : -1;
}

static int32_t startReading(PasharuTrackReader *input, AVAsset *asset, AVAssetTrack *track,
                             NSDictionary *settings, CMTime seek) {
    NSError *error = nil;
    input.reader = [[AVAssetReader alloc] initWithAsset:asset error:&error];
    if (!input.reader) return failure(error);
    input.output = [[AVAssetReaderTrackOutput alloc] initWithTrack:track outputSettings:settings];
    input.output.alwaysCopiesSampleData = NO;
    if (![input.reader canAddOutput:input.output]) return -3;
    [input.reader addOutput:input.output];
    if (seek.value > 0) input.reader.timeRange = CMTimeRangeMake(seek, kCMTimePositiveInfinity);
    if (![input.reader startReading]) return failure(input.reader.error);
    return 0;
}

int32_t pasharu_reader_open(const uint16_t *path, uint32_t length, uint32_t width,
                            uint32_t height, int64_t seek, void **out) {
    @autoreleasepool {
        @try {
            NSString *name = [[NSString alloc] initWithCharacters:path length:length];
            AVURLAsset *asset = [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:name]
                options:@{AVURLAssetPreferPreciseDurationAndTimingKey: @YES}];
            AVAssetTrack *track = [asset tracksWithMediaType:AVMediaTypeVideo].firstObject;
            if (!track || track.naturalSize.width != width || track.naturalSize.height != height) return -2;
            PasharuVideoReader *video = [PasharuVideoReader new];
            video.width = width;
            video.height = height;
            int32_t result = startReading(video, asset, track, @{
                (NSString *)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA)
            }, CMTimeMake(seek, 10000000));
            if (result) return result;
            *out = (__bridge_retained void *)video;
            return 0;
        } @catch (NSException *exception) {
            return -4;
        }
    }
}

int32_t pasharu_reader_next(void *handle, uint8_t *rgba, uint32_t bytes, int64_t *pts) {
    @autoreleasepool {
        PasharuVideoReader *video = (__bridge PasharuVideoReader *)handle;
        CMSampleBufferRef sample = NULL;
        CVPixelBufferRef pixels = NULL;
        BOOL locked = NO;
        @try {
            sample = [video.output copyNextSampleBuffer];
            if (!sample) return video.reader.status == AVAssetReaderStatusCompleted ? 1 : failure(video.reader.error);
            CMTime time = CMSampleBufferGetPresentationTimeStamp(sample);
            if (!CMTIME_IS_NUMERIC(time)) return -5;
            *pts = CMTimeConvertScale(time, 10000000, kCMTimeRoundingMethod_Default).value;
            pixels = CMSampleBufferGetImageBuffer(sample);
            const size_t w = video.width, h = video.height;
            if (!pixels || CVPixelBufferGetPixelFormatType(pixels) != kCVPixelFormatType_32BGRA ||
                CVPixelBufferGetWidth(pixels) != w || CVPixelBufferGetHeight(pixels) != h || bytes != w*h*4) return -6;
            if (CVPixelBufferLockBaseAddress(pixels, kCVPixelBufferLock_ReadOnly) != kCVReturnSuccess) return -7;
            locked = YES;
            const uint8_t *src = CVPixelBufferGetBaseAddress(pixels);
            const size_t stride = CVPixelBufferGetBytesPerRow(pixels);
            if (!src || stride < w*4) return -8;
            for (size_t y = 0; y < h; ++y) {
                const uint8_t *row = src + y * stride;
                for (size_t x = 0; x < w*4; x += 4) {
                    rgba[x] = row[x+2];
                    rgba[x+1] = row[x+1];
                    rgba[x+2] = row[x];
                    rgba[x+3] = 255;
                }
                rgba += w*4;
            }
            return 0;
        } @catch (NSException *exception) {
            return -9;
        } @finally {
            if (locked) CVPixelBufferUnlockBaseAddress(pixels, kCVPixelBufferLock_ReadOnly);
            if (sample) CFRelease(sample);
        }
    }
}

void pasharu_reader_close(void *handle) {
    @autoreleasepool {
        (void)(__bridge_transfer PasharuTrackReader *)handle;
    }
}

int32_t pasharu_pcm_open(const uint16_t *path, uint32_t length, int64_t seek, void **out) {
    @autoreleasepool {
        @try {
            NSString *name = [[NSString alloc] initWithCharacters:path length:length];
            AVURLAsset *asset = [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:name]
                options:@{AVURLAssetPreferPreciseDurationAndTimingKey: @YES}];
            AVAssetTrack *track = [asset tracksWithMediaType:AVMediaTypeAudio].firstObject;
            if (!track) return -2;
            PasharuTrackReader *audio = [PasharuTrackReader new];
            int32_t result = startReading(audio, asset, track, @{
                AVFormatIDKey: @(kAudioFormatLinearPCM), AVLinearPCMBitDepthKey: @16,
                AVLinearPCMIsFloatKey: @NO, AVLinearPCMIsBigEndianKey: @NO,
                AVLinearPCMIsNonInterleaved: @NO
            }, CMTimeMake(seek, 48000));
            if (result) return result;
            *out = (__bridge_retained void *)audio;
            return 0;
        } @catch (NSException *exception) {
            return -4;
        }
    }
}

int32_t pasharu_pcm_next(void *handle, int16_t *pcm, uint32_t capacity, int64_t *position, uint32_t *frames) {
    @autoreleasepool {
        PasharuTrackReader *audio = (__bridge PasharuTrackReader *)handle;
        CMSampleBufferRef sample = NULL;
        @try {
            sample = [audio.output copyNextSampleBuffer];
            if (!sample) return audio.reader.status == AVAssetReaderStatusCompleted ? 1 : failure(audio.reader.error);
            CMTime time = CMSampleBufferGetPresentationTimeStamp(sample);
            const AudioStreamBasicDescription *format =
                CMAudioFormatDescriptionGetStreamBasicDescription(CMSampleBufferGetFormatDescription(sample));
            CMItemCount count = CMSampleBufferGetNumSamples(sample);
            if (!CMTIME_IS_NUMERIC(time) || !format || format->mSampleRate != 48000 ||
                format->mChannelsPerFrame != 2 || format->mBytesPerFrame != 4 ||
                format->mBitsPerChannel != 16 || count <= 0 || count > capacity) return -5;
            CMBlockBufferRef buffer = CMSampleBufferGetDataBuffer(sample);
            if (!buffer || CMBlockBufferGetDataLength(buffer) != (size_t)count * 4) return -6;
            *position = CMTimeConvertScale(time, 48000, kCMTimeRoundingMethod_Default).value;
            *frames = (uint32_t)count;
            return CMBlockBufferCopyDataBytes(buffer, 0, (size_t)count * 4, pcm);
        } @catch (NSException *exception) {
            return -7;
        } @finally {
            if (sample) CFRelease(sample);
        }
    }
}

void pasharu_pcm_close(void *handle) {
    pasharu_reader_close(handle);
}
