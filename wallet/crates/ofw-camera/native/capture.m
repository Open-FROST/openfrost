// AVFoundation owns the sample. Its luma plane stays locked only during delivery.
#import <AVFoundation/AVFoundation.h>
#import <objc/runtime.h>
#import "camera_limits.h"
#include <stdbool.h>

static const OSType CaptureFormat = kCVPixelFormatType_420YpCbCr8BiPlanarFullRange;

typedef void (*Deliver)(const void *, const uint8_t *, size_t, size_t, size_t, size_t);

@interface OFWFrameTarget : NSObject {
@public
    const void *context;
    Deliver deliver;
}
@end

@implementation OFWFrameTarget
@end

static void copyLuma(OFWFrameTarget *target, CVImageBufferRef image) {
    const size_t luma = 0;
    const size_t planes = 2;
    const CVPixelBufferLockFlags flags = kCVPixelBufferLock_ReadOnly;
    if (!image || CFGetTypeID(image) != CVPixelBufferGetTypeID() ||
        !CVPixelBufferIsPlanar(image) ||
        CVPixelBufferGetPixelFormatType(image) != CaptureFormat ||
        CVPixelBufferGetPlaneCount(image) != planes) {
        return;
    }
    size_t width = CVPixelBufferGetWidthOfPlane(image, luma);
    size_t height = CVPixelBufferGetHeightOfPlane(image, luma);
    size_t stride = CVPixelBufferGetBytesPerRowOfPlane(image, luma);
    size_t bytes;
    // Separate planes can have no aggregate data size. Only plane zero is borrowed.
    if (!width || !height || stride < width || __builtin_mul_overflow(stride, height, &bytes) ||
        width != CVPixelBufferGetWidth(image) || height != CVPixelBufferGetHeight(image) ||
        CVPixelBufferLockBaseAddress(image, flags) != kCVReturnSuccess) {
        return;
    }
    @try {
        const uint8_t *base = CVPixelBufferGetBaseAddressOfPlane(image, luma);
        if (base) {
            target->deliver(target->context, base, width, height, stride, bytes);
        }
    } @finally {
        CVPixelBufferUnlockBaseAddress(image, flags);
    }
}

static void receiveFrame(OFWFrameTarget *target, SEL selector, AVCaptureOutput *output,
                         CMSampleBufferRef sample, AVCaptureConnection *connection) {
    (void)selector;
    (void)output;
    (void)connection;
    @autoreleasepool {
        @try {
            if (target->context && sample && CMSampleBufferDataIsReady(sample)) {
                CVImageBufferRef image = CMSampleBufferGetImageBuffer(sample);
                if (image) {
                    copyLuma(target, image);
                }
            }
        } @catch (...) {
            // One bad sample must not unwind into the delivery queue.
        }
    }
}

static Class delegateClass(void) {
    static Class registered;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        Protocol *protocol = @protocol(AVCaptureVideoDataOutputSampleBufferDelegate);
        SEL selector = @selector(captureOutput:didOutputSampleBuffer:fromConnection:);
        struct objc_method_description method =
            protocol_getMethodDescription(protocol, selector, NO, YES);
        Class cls = objc_allocateClassPair(OFWFrameTarget.class, "OFWCameraDelegate", 0);
        if (!cls) {
            return;
        }
        if (!method.types || !class_addProtocol(cls, protocol) ||
            !class_addMethod(cls, selector, (IMP)receiveFrame, method.types)) {
            objc_disposeClassPair(cls);
            return;
        }
        objc_registerClassPair(cls);
        registered = cls;
    });
    return registered;
}

static bool connectOutput(AVCaptureSession *session, AVCaptureVideoDataOutput *output) {
    NSMutableArray *sizes = [NSMutableArray arrayWithObject:AVCaptureSessionPreset1280x720];
    if (@available(macOS 10.15, *)) {
        [sizes addObject:AVCaptureSessionPreset1920x1080];
    }
    [sizes addObject:AVCaptureSessionPreset640x480];
    for (NSString *preset in sizes) {
        if (![session canSetSessionPreset:preset]) {
            continue;
        }
        session.sessionPreset = preset;
        if (![session canAddOutput:output]) {
            continue;
        }
        // The connected device format determines the available pixel formats.
        [session addOutput:output];
        if ([output.availableVideoCVPixelFormatTypes containsObject:@(CaptureFormat)]) {
            return true;
        }
        [session removeOutput:output];
    }
    return false;
}

@interface OFWCameraSession : NSObject {
    AVCaptureSession *_session;
    AVCaptureVideoDataOutput *_output;
    OFWFrameTarget *_target;
    dispatch_queue_t _queue;
}
@end

@implementation OFWCameraSession
- (AVCaptureDeviceInput *)inputFor:(NSString *)uid status:(NSInteger *)status {
    AVCaptureDevice *device = [AVCaptureDevice deviceWithUniqueID:uid];
    if (![device.uniqueID isEqualToString:uid] || ![device hasMediaType:AVMediaTypeVideo]) {
        return nil;
    }
    // Creating an input can itself display a prompt. Recheck after device lookup.
    if (@available(macOS 10.14, *)) {
        *status = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeVideo];
        if (*status != AVAuthorizationStatusAuthorized) {
            return nil;
        }
    } else {
        return nil;
    }
    return [AVCaptureDeviceInput deviceInputWithDevice:device error:NULL];
}

- (BOOL)configure:(NSString *)uid status:(NSInteger *)status {
    AVCaptureDeviceInput *input = [self inputFor:uid status:status];
    _session = [AVCaptureSession new];
    if (!input || ![_session canAddInput:input]) {
        return NO;
    }
    [_session addInput:input];
    _output = [AVCaptureVideoDataOutput new];
    if (!_output || !connectOutput(_session, _output)) {
        return NO;
    }
    _output.videoSettings = @{(__bridge NSString *)kCVPixelBufferPixelFormatTypeKey: @(CaptureFormat)};
    _output.alwaysDiscardsLateVideoFrames = YES;
    return YES;
}

- (BOOL)start:(const void *)context deliver:(Deliver)deliver {
    _target = [delegateClass() new];
    _queue = dispatch_queue_create("org.openfrost.camera", DISPATCH_QUEUE_SERIAL);
    if (!_target || !_queue) {
        return NO;
    }
    _target->context = context;
    _target->deliver = deliver;
    [_output setSampleBufferDelegate:(id<AVCaptureVideoDataOutputSampleBufferDelegate>)_target
                               queue:_queue];
    [_session startRunning];
    return _session.isRunning;
}

- (void)stop {
    @try {
        [_output setSampleBufferDelegate:nil queue:NULL];
    } @catch (...) {}
    @try {
        [_session stopRunning];
    } @catch (...) {}
    // Clear the borrow on the same serial queue as every use. Even a late
    // delivery after a failed detach can no longer reach the Rust allocation.
    OFWFrameTarget *target = _target;
    if (_queue && target) {
        dispatch_sync(_queue, ^{
            target->context = NULL;
        });
    }
}
@end

void *ofw_camera_open(const uint8_t *bytes, size_t length, const void *context,
                      Deliver deliver, NSInteger *status) {
    @autoreleasepool {
        if (!bytes || !length || length > MaxDeviceBytes) {
            return NULL;
        }
        OFWCameraSession *capture = nil;
        @try {
            NSString *uid = [[NSString alloc] initWithBytes:bytes length:length
                                                   encoding:NSUTF8StringEncoding];
            capture = [OFWCameraSession new];
            if (uid.length && [capture configure:uid status:status] && [capture start:context deliver:deliver]) {
                return (__bridge_retained void *)capture;
            }
        } @catch (...) {}
        [capture stop];
        return NULL;
    }
}

void ofw_camera_close(void *handle) {
    @autoreleasepool {
        OFWCameraSession *capture = (__bridge_transfer OFWCameraSession *)handle;
        [capture stop];
    }
}
