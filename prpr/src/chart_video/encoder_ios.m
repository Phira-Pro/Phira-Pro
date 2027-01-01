#import <AVFoundation/AVFoundation.h>
#import <AudioToolbox/AudioToolbox.h>
#import <CoreVideo/CoreVideo.h>
#import <stdbool.h>
#import <string.h>

@interface PhiraVideoEncoder : NSObject
@property(nonatomic, strong) AVAssetWriter *writer;
@property(nonatomic, strong) AVAssetWriterInput *video;
@property(nonatomic, strong) AVAssetWriterInputPixelBufferAdaptor *pixels;
@property(nonatomic, strong) AVAssetReader *reader;
@property(nonatomic, strong) dispatch_group_t audioDone;
@property(nonatomic) uint32_t width;
@property(nonatomic) uint32_t height;
@property(nonatomic) uint32_t fps;
@property(nonatomic) int64_t frame;
@end

@implementation PhiraVideoEncoder
@end

static void report(char **error, NSError *cause, NSString *fallback) {
    *error = strdup((cause.localizedDescription ?: fallback).UTF8String);
}

static NSURL *fileURL(const char *path) {
    NSString *value = [NSFileManager.defaultManager stringWithFileSystemRepresentation:path length:strlen(path)];
    return [NSURL fileURLWithPath:value];
}

static bool waitForInput(AVAssetWriterInput *input, AVAssetWriter *writer) {
    NSTimeInterval limit = NSProcessInfo.processInfo.systemUptime + 30;
    while (writer.status == AVAssetWriterStatusWriting && NSProcessInfo.processInfo.systemUptime < limit) {
        if (input.readyForMoreMediaData) {
            return true;
        }
        [NSThread sleepForTimeInterval:0.002];
    }
    return false;
}

void *phira_video_open(const char *out, const char *soundtrack, uint32_t width, uint32_t height, uint32_t fps, char **error) {
    @autoreleasepool {
        NSURL *outputURL = fileURL(out);
        [NSFileManager.defaultManager removeItemAtURL:outputURL error:NULL];
        NSError *cause = nil;
        AVAssetWriter *writer = [[AVAssetWriter alloc] initWithURL:outputURL fileType:AVFileTypeMPEG4 error:&cause];
        if (!writer) {
            report(error, cause, @"Couldn't create the MP4");
            return NULL;
        }
        NSDictionary *videoSettings = @{
            AVVideoCodecKey: AVVideoCodecTypeH264,
            AVVideoWidthKey: @(width),
            AVVideoHeightKey: @(height),
        };
        if (![writer canApplyOutputSettings:videoSettings forMediaType:AVMediaTypeVideo]) {
            report(error, nil, @"This device can't encode H.264 at the selected resolution");
            return NULL;
        }
        AVAssetWriterInput *video = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeVideo outputSettings:videoSettings];
        AVAssetWriterInputPixelBufferAdaptor *pixels = [AVAssetWriterInputPixelBufferAdaptor
            assetWriterInputPixelBufferAdaptorWithAssetWriterInput:video sourcePixelBufferAttributes:@{
                (NSString *)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA),
                (NSString *)kCVPixelBufferWidthKey: @(width),
                (NSString *)kCVPixelBufferHeightKey: @(height),
            }];
        AVURLAsset *asset = [AVURLAsset URLAssetWithURL:fileURL(soundtrack) options:nil];
        AVAssetTrack *track = [asset tracksWithMediaType:AVMediaTypeAudio].firstObject;
        if (!track) {
            report(error, nil, @"Couldn't read the mixed audio track");
            return NULL;
        }
        AVAssetReader *reader = [[AVAssetReader alloc] initWithAsset:asset error:&cause];
        AVAssetReaderTrackOutput *pcm = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:track
            outputSettings:@{AVFormatIDKey: @(kAudioFormatLinearPCM)}];
        AVAssetWriterInput *audio = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeAudio outputSettings:@{
            AVFormatIDKey: @(kAudioFormatMPEG4AAC),
            AVSampleRateKey: @44100,
            AVNumberOfChannelsKey: @2,
            AVEncoderBitRateKey: @192000,
        }];
        if (!reader || ![reader canAddOutput:pcm] || ![writer canAddInput:video] || ![writer canAddInput:audio]) {
            report(error, cause, @"Couldn't create the video or audio track");
            return NULL;
        }
        [reader addOutput:pcm];
        [writer addInput:video];
        [writer addInput:audio];
        writer.shouldOptimizeForNetworkUse = YES;
        if (![reader startReading] || ![writer startWriting]) {
            [reader cancelReading];
            report(error, writer.error ?: reader.error, @"Couldn't start video encoding");
            return NULL;
        }
        [writer startSessionAtSourceTime:kCMTimeZero];

        PhiraVideoEncoder *encoder = [PhiraVideoEncoder new];
        encoder.writer = writer;
        encoder.video = video;
        encoder.pixels = pixels;
        encoder.reader = reader;
        encoder.width = width;
        encoder.height = height;
        encoder.fps = fps;
        encoder.audioDone = dispatch_group_create();
        dispatch_group_async(encoder.audioDone, dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
            while (reader.status == AVAssetReaderStatusReading && waitForInput(audio, writer)) {
                @autoreleasepool {
                    CMSampleBufferRef sample = [pcm copyNextSampleBuffer];
                    if (!sample) {
                        break;
                    }
                    BOOL written = [audio appendSampleBuffer:sample];
                    CFRelease(sample);
                    if (!written) {
                        break;
                    }
                }
            }
            if (reader.status == AVAssetReaderStatusReading) {
                [reader cancelReading];
            }
            if (writer.status == AVAssetWriterStatusWriting) {
                [audio markAsFinished];
            }
        });
        return (__bridge_retained void *)encoder;
    }
}

bool phira_video_write(void *handle, const uint8_t *rgba, char **error) {
    @autoreleasepool {
        PhiraVideoEncoder *encoder = (__bridge PhiraVideoEncoder *)handle;
        if (!waitForInput(encoder.video, encoder.writer)) {
            report(error, encoder.writer.error, @"Timed out waiting for the video encoder");
            return false;
        }
        CVPixelBufferRef buffer = NULL;
        CVPixelBufferPoolRef pool = encoder.pixels.pixelBufferPool;
        if (!pool || CVPixelBufferPoolCreatePixelBuffer(kCFAllocatorDefault, pool, &buffer) != kCVReturnSuccess) {
            report(error, encoder.writer.error, @"Couldn't allocate a video frame");
            return false;
        }
        if (CVPixelBufferLockBaseAddress(buffer, 0) != kCVReturnSuccess) {
            CVPixelBufferRelease(buffer);
            report(error, nil, @"Couldn't write the video frame");
            return false;
        }
        uint8_t *target = CVPixelBufferGetBaseAddress(buffer);
        size_t stride = CVPixelBufferGetBytesPerRow(buffer);
        for (uint32_t row = 0; row < encoder.height; ++row) {
            const uint8_t *source = rgba + (encoder.height - row - 1) * (size_t)encoder.width * 4;
            uint8_t *dest = target + row * stride;
            for (uint32_t column = 0; column < encoder.width; ++column, source += 4, dest += 4) {
                dest[0] = source[2];
                dest[1] = source[1];
                dest[2] = source[0];
                dest[3] = 255;
            }
        }
        CVPixelBufferUnlockBaseAddress(buffer, 0);
        BOOL written = [encoder.pixels appendPixelBuffer:buffer
            withPresentationTime:CMTimeMake(encoder.frame, encoder.fps)];
        CVPixelBufferRelease(buffer);
        if (!written) {
            report(error, encoder.writer.error, @"Failed to encode the video frame");
            return false;
        }
        ++encoder.frame;
        return true;
    }
}

bool phira_video_finish(void *handle, char **error) {
    @autoreleasepool {
        PhiraVideoEncoder *encoder = (__bridge PhiraVideoEncoder *)handle;
        if (encoder.writer.status != AVAssetWriterStatusWriting) {
            report(error, encoder.writer.error, @"Video encoding was interrupted");
            return false;
        }
        [encoder.video markAsFinished];
        if (dispatch_group_wait(encoder.audioDone, dispatch_time(DISPATCH_TIME_NOW, 60 * NSEC_PER_SEC)) ||
            encoder.reader.status != AVAssetReaderStatusCompleted || encoder.writer.status != AVAssetWriterStatusWriting) {
            report(error, encoder.writer.error ?: encoder.reader.error, @"Audio track encoding didn't finish");
            return false;
        }
        [encoder.writer endSessionAtSourceTime:CMTimeMake(encoder.frame, encoder.fps)];
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        [encoder.writer finishWritingWithCompletionHandler:^{ dispatch_semaphore_signal(done); }];
        if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 60 * NSEC_PER_SEC)) ||
            encoder.writer.status != AVAssetWriterStatusCompleted) {
            report(error, encoder.writer.error, @"MP4 muxing didn't finish");
            return false;
        }
        return true;
    }
}

void phira_video_close(void *handle) {
    @autoreleasepool {
        PhiraVideoEncoder *encoder = (__bridge_transfer PhiraVideoEncoder *)handle;
        if (encoder.writer.status == AVAssetWriterStatusWriting) {
            [encoder.writer cancelWriting];
        }
        if (encoder.reader.status == AVAssetReaderStatusReading) {
            [encoder.reader cancelReading];
        }
        dispatch_group_wait(encoder.audioDone, DISPATCH_TIME_FOREVER);
    }
}
