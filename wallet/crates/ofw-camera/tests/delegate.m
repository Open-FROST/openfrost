// Exercise the actual registered delegate with CoreMedia samples, without a device.
#import "capture.m"
#import <objc/message.h>
#include <assert.h>
#include <stdio.h>

enum { Width = 16, Height = 12, LumaValue = 73, Expected = 1 };
static unsigned calls;

static void inspect(const void *context, const uint8_t *base, size_t w, size_t h,
                    size_t stride, size_t size) {
    assert(context == &calls && base != NULL && w == Width && h == Height);
    assert(stride >= w && size >= (h - 1) * stride + w);
    for (size_t y = 0; y < h; ++y) {
        for (size_t x = 0; x < w; ++x) {
            assert(base[y * stride + x] == LumaValue);
        }
    }
    ++calls;
}

static CMSampleBufferRef sample(OSType format) {
    CVPixelBufferRef image = NULL;
    assert(CVPixelBufferCreate(NULL, Width, Height, format, NULL, &image) == kCVReturnSuccess);
    assert(CVPixelBufferLockBaseAddress(image, 0) == kCVReturnSuccess);
    for (size_t plane = 0; plane < CVPixelBufferGetPlaneCount(image); ++plane) {
        uint8_t *p = CVPixelBufferGetBaseAddressOfPlane(image, plane);
        size_t h = CVPixelBufferGetHeightOfPlane(image, plane);
        size_t stride = CVPixelBufferGetBytesPerRowOfPlane(image, plane);
        memset(p, plane ? 0 : LumaValue, h * stride);
    }
    assert(CVPixelBufferUnlockBaseAddress(image, 0) == kCVReturnSuccess);
    CMVideoFormatDescriptionRef desc = NULL;
    assert(CMVideoFormatDescriptionCreateForImageBuffer(NULL, image, &desc) == noErr);
    CMSampleTimingInfo time = { kCMTimeInvalid, kCMTimeZero, kCMTimeInvalid };
    CMSampleBufferRef buffer = NULL;
    assert(CMSampleBufferCreateReadyWithImageBuffer(NULL, image, desc, &time, &buffer) == noErr);
    CFRelease(desc);
    CVPixelBufferRelease(image);
    return buffer;
}

static void sendSample(OFWFrameTarget *target, OSType format) {
    CMSampleBufferRef buffer = sample(format);
    SEL sel = @selector(captureOutput:didOutputSampleBuffer:fromConnection:);
    typedef void (*Send)(id, SEL, AVCaptureOutput *, CMSampleBufferRef, AVCaptureConnection *);
    ((Send)objc_msgSend)(target, sel, nil, buffer, nil);
    CFRelease(buffer);
}

int main(void) {
    @autoreleasepool {
        OFWFrameTarget *target = [delegateClass() new];
        assert(target != nil && target.class == delegateClass());
        assert([target conformsToProtocol:@protocol(AVCaptureVideoDataOutputSampleBufferDelegate)]);
        target->context = &calls;
        target->deliver = inspect;
        dispatch_queue_t queue = dispatch_queue_create("org.openfrost.synthetic", DISPATCH_QUEUE_SERIAL);
        dispatch_sync(queue, ^{
            sendSample(target, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange);
            assert(!calls);
            sendSample(target, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange);
            assert(calls == Expected);
            target->context = NULL;
            sendSample(target, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange);
            assert(calls == Expected);
        });
        puts("Delivered full-range luma and ignored video range and late samples.");
    }
}
