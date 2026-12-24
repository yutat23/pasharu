#import <AVFoundation/AVFoundation.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import "input.h"

int64_t pasharu_input_clock(void) {
    CMTime now = CMClockGetTime(CMClockGetHostTimeClock());
    return CMTimeConvertScale(now, 48000, kCMTimeRoundingMethod_Default).value;
}

int32_t pasharu_mic_permission(int32_t request) {
    @autoreleasepool {
        // 使用目的がない実行ファイルでは、OS の許可要求そのものがプロセスを終了させる。
        if (![NSBundle.mainBundle objectForInfoDictionaryKey:@"NSMicrophoneUsageDescription"]) return -101;
        AVAuthorizationStatus status = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
        if (status == AVAuthorizationStatusAuthorized) return 0;
        if (status != AVAuthorizationStatusNotDetermined) return -102;
        if (request) [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL ok) {
            (void)ok;
        }];
        return 1;
    }
}

@interface PasharuPacket : NSObject
@property(nonatomic) int64_t position;
@property(nonatomic, strong) NSData *pcm;
@end

@implementation PasharuPacket
@end

// ScreenCaptureKit は通常チャンネル別の float、マイクは 16 ビットのモノラル。
// 機器のバッファはコールバックから戻る前に解放する。
static NSData *copyPCM(CMSampleBufferRef sample) {
    CMFormatDescriptionRef description = CMSampleBufferGetFormatDescription(sample);
    if (!description || CMFormatDescriptionGetMediaType(description) != kCMMediaType_Audio) return nil;
    const AudioStreamBasicDescription *format =
        CMAudioFormatDescriptionGetStreamBasicDescription(description);
    CMItemCount count = CMSampleBufferGetNumSamples(sample);
    if (!format || format->mFormatID != kAudioFormatLinearPCM || format->mSampleRate != 48000 ||
        (format->mFormatFlags & kAudioFormatFlagIsBigEndian) ||
        format->mChannelsPerFrame < 1 || format->mChannelsPerFrame > 2 || count <= 0 || count > 16384) return nil;
    BOOL floating = (format->mFormatFlags & kAudioFormatFlagIsFloat) != 0;
    BOOL separate = (format->mFormatFlags & kAudioFormatFlagIsNonInterleaved) != 0;
    if (floating ? format->mBitsPerChannel != 32 :
        (format->mBitsPerChannel != 16 || !(format->mFormatFlags & kAudioFormatFlagIsSignedInteger))) return nil;
    UInt32 channels = format->mChannelsPerFrame;
    UInt32 stride = separate ? 1 : channels;
    UInt32 bytes = stride * (floating ? 4 : 2);
    if (format->mBytesPerFrame != bytes) return nil;

    struct { AudioBufferList list; AudioBuffer extra; } buffers = {};
    AudioBufferList *list = &buffers.list;
    // 1 バッファのときに 2 個分のサイズを渡すと、モノラルでも ArrayTooSmall になる環境がある。
    UInt32 planes = separate ? channels : 1;
    size_t listSize = planes == 2 ? sizeof(buffers) : sizeof(AudioBufferList);
    CMBlockBufferRef retained = NULL;
    OSStatus status = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
        sample, NULL, list, listSize, NULL, NULL,
        kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment, &retained);
    if (status) return nil;
    @try {
        if (list->mNumberBuffers != planes) return nil;
        NSMutableData *data = [NSMutableData dataWithLength:(size_t)count * 4];
        int16_t *out = data.mutableBytes;
        for (UInt32 c = 0; c < 2; ++c) {
            UInt32 channel = channels == 1 ? 0 : c;
            const AudioBuffer *buffer = &list->mBuffers[separate ? channel : 0];
            if (!buffer->mData || buffer->mDataByteSize < (size_t)count * bytes) return nil;
            UInt32 index = separate ? 0 : channel;
            for (CMItemCount i = 0; i < count; ++i, index += stride) {
                if (floating) {
                    float value = ((const float *)buffer->mData)[index];
                    out[2 * i + c] = isfinite(value) ? (int16_t)lrintf(fmaxf(-1, fminf(1, value)) * 32767) : 0;
                } else {
                    out[2 * i + c] = ((const int16_t *)buffer->mData)[index];
                }
            }
        }
        return data;
    } @finally {
        if (retained) CFRelease(retained);
    }
}

@interface PasharuAudioInput : NSObject <AVCaptureAudioDataOutputSampleBufferDelegate, SCStreamOutput, SCStreamDelegate>
@property(nonatomic, strong) AVCaptureSession *mic;
@property(nonatomic, strong) AVCaptureAudioDataOutput *output;
@property(nonatomic, strong) SCStream *system;
@property(nonatomic, strong) dispatch_queue_t queue;
@property(nonatomic, strong) NSMutableArray<PasharuPacket *> *packets;
@property(nonatomic) NSUInteger bytes;
@property(atomic) int32_t error;
@property(atomic) BOOL closing;
@end

@implementation PasharuAudioInput

- (int32_t)openMicrophone {
    if (pasharu_mic_permission(0) != 0) return -102;
    AVCaptureDevice *device = [AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeAudio];
    if (!device) return -103;
    NSError *error = nil;
    AVCaptureDeviceInput *input = [AVCaptureDeviceInput deviceInputWithDevice:device error:&error];
    if (!input) return (int32_t)error.code ?: -104;
    self.mic = [AVCaptureSession new];
    self.output = [AVCaptureAudioDataOutput new];
    self.output.audioSettings = @{
        AVFormatIDKey: @(kAudioFormatLinearPCM), AVNumberOfChannelsKey: @1, AVSampleRateKey: @48000,
        AVLinearPCMBitDepthKey: @16, AVLinearPCMIsBigEndianKey: @NO,
        AVLinearPCMIsFloatKey: @NO, AVLinearPCMIsNonInterleaved: @NO
    };
    [self.output setSampleBufferDelegate:self queue:self.queue];
    if (![self.mic canAddInput:input]) return -104;
    [self.mic addInput:input];
    if (![self.mic canAddOutput:self.output]) return -104;
    [self.mic addOutput:self.output];
    [self.mic startRunning];
    return self.mic.running ? 0 : -104;
}

- (int32_t)openSystem:(uint32_t)displayID {
    __block SCDisplay *display = nil;
    dispatch_semaphore_t found = dispatch_semaphore_create(0);
    [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:YES
        completionHandler:^(SCShareableContent *content, NSError *error) {
            if (!error) for (SCDisplay *item in content.displays) {
                if (item.displayID == displayID) { display = item; break; }
            }
            dispatch_semaphore_signal(found);
        }];
    if (dispatch_semaphore_wait(found, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC))) return -105;
    if (!display) return -106;
    SCContentFilter *filter = [[SCContentFilter alloc] initWithDisplay:display excludingWindows:@[]];
    SCStreamConfiguration *config = [SCStreamConfiguration new];
    // 映像の取得は既存の録画側だけで行う。ここには音声の出力先だけを登録する。
    config.width = config.height = 2;
    config.minimumFrameInterval = CMTimeMake(1, 1);
    config.showsCursor = NO;
    config.capturesAudio = YES;
    config.excludesCurrentProcessAudio = YES;
    config.sampleRate = 48000;
    config.channelCount = 2;
    self.system = [[SCStream alloc] initWithFilter:filter configuration:config delegate:self];
    NSError *error = nil;
    if (![self.system addStreamOutput:self type:SCStreamOutputTypeAudio sampleHandlerQueue:self.queue error:&error])
        return (int32_t)error.code ?: -107;
    dispatch_semaphore_t started = dispatch_semaphore_create(0);
    __block int32_t result = 0;
    [self.system startCaptureWithCompletionHandler:^(NSError *error) {
        if (error) result = (int32_t)error.code ?: -107;
        if (self.closing && !error) [self.system stopCaptureWithCompletionHandler:nil];
        dispatch_semaphore_signal(started);
    }];
    if (dispatch_semaphore_wait(started, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC))) return -105;
    return result;
}

- (void)close {
    self.closing = YES;
    [self.output setSampleBufferDelegate:nil queue:NULL];
    if (self.mic.running) [self.mic stopRunning];
    if (self.system) {
        [self.system removeStreamOutput:self type:SCStreamOutputTypeAudio error:NULL];
        [self.system stopCaptureWithCompletionHandler:nil];
    }
}

- (void)accept:(CMSampleBufferRef)sample clock:(CMClockRef)clock {
    @autoreleasepool {
        if (self.closing || !CMSampleBufferDataIsReady(sample) || !CMSampleBufferGetNumSamples(sample)) return;
        CMTime time = CMSampleBufferGetPresentationTimeStamp(sample);
        if (clock) time = CMSyncConvertTime(time, clock, CMClockGetHostTimeClock());
        PasharuPacket *packet = [PasharuPacket new];
        packet.pcm = copyPCM(sample);
        if (!packet.pcm || !CMTIME_IS_NUMERIC(time)) {
            self.error = -108;
            return;
        }
        packet.position = CMTimeConvertScale(time, 48000, kCMTimeRoundingMethod_Default).value;
        @synchronized(self.packets) {
            // 映像側が遅れても未処理の音声は 1 秒までに抑える。
            while (self.packets.count && (self.bytes + packet.pcm.length > 48000 * 4 || self.packets.count >= 128)) {
                self.bytes -= self.packets.firstObject.pcm.length;
                [self.packets removeObjectAtIndex:0];
            }
            [self.packets addObject:packet];
            self.bytes += packet.pcm.length;
        }
    }
}

- (void)captureOutput:(AVCaptureOutput *)output didOutputSampleBuffer:(CMSampleBufferRef)sample
       fromConnection:(AVCaptureConnection *)connection {
    [self accept:sample clock:self.mic.synchronizationClock];
}

- (void)stream:(SCStream *)stream didOutputSampleBuffer:(CMSampleBufferRef)sample ofType:(SCStreamOutputType)type {
    if (type == SCStreamOutputTypeAudio) [self accept:sample clock:NULL];
}

- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    self.error = (int32_t)error.code ?: -109;
}
@end

int32_t pasharu_input_open(int32_t source, uint32_t display, void **out) {
    @autoreleasepool {
        PasharuAudioInput *input = [PasharuAudioInput new];
        @try {
            input.packets = [NSMutableArray array];
            input.queue = dispatch_queue_create("pasharu.record.audio", DISPATCH_QUEUE_SERIAL);
            int32_t result = source == 1 ? [input openMicrophone] : source == 2 ? [input openSystem:display] : -110;
            if (result) {
                [input close];
                return result;
            }
            *out = (__bridge_retained void *)input;
            return 0;
        } @catch (NSException *exception) {
            [input close];
            return -111;
        }
    }
}

int32_t pasharu_input_next(void *handle, int16_t *pcm, uint32_t capacity,
                           int64_t *position, uint32_t *frames) {
    @autoreleasepool {
        PasharuAudioInput *input = (__bridge PasharuAudioInput *)handle;
        if (input.error) return input.error;
        PasharuPacket *packet = nil;
        @synchronized(input.packets) {
            packet = input.packets.firstObject;
            if (packet) {
                input.bytes -= packet.pcm.length;
                [input.packets removeObjectAtIndex:0];
            }
        }
        if (!packet) return input.mic && !input.mic.running ? -109 : 1;
        if (packet.pcm.length / 4 > capacity) return -108;
        *frames = (uint32_t)(packet.pcm.length / 4);
        *position = packet.position;
        memcpy(pcm, packet.pcm.bytes, packet.pcm.length);
        return 0;
    }
}

void pasharu_input_close(void *handle) {
    @autoreleasepool {
        PasharuAudioInput *input = (__bridge_transfer PasharuAudioInput *)handle;
        [input close];
    }
}
