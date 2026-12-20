// Synthetic buffers only. This executable never requests a camera or permission.
#import "capture.m"
#import "devices.m"
#include <stdio.h>

enum { Width = 16, Height = 12, Stride = 32, Planes = 2 };
static size_t delivered;
static const uint8_t *observed;

static void inspect(const void *context, const uint8_t *base, size_t width, size_t height,
                    size_t stride, size_t size) {
    (void)context;
    (void)width;
    (void)height;
    (void)stride;
    observed = base;
    delivered = size;
}

static bool separatePlanes(OFWFrameTarget *target) {
    uint8_t luma[Height * Stride] = {0};
    uint8_t chroma[Height / 2 * Stride] = {0};
    void *bases[] = {luma, chroma};
    size_t widths[] = {Width, Width / 2};
    size_t heights[] = {Height, Height / 2};
    size_t strides[] = {Stride, Stride};
    CVPixelBufferRef image = NULL;
    CVReturn result = CVPixelBufferCreateWithPlanarBytes(NULL, Width, Height,
        kCVPixelFormatType_420YpCbCr8BiPlanarFullRange, NULL, 0, Planes, bases,
        widths, heights, strides, NULL, NULL, NULL, &image);
    if (result != kCVReturnSuccess) {
        return false;
    }
    copyLuma(target, image);
    CVPixelBufferRelease(image);
    printf("Separate planes delivered %zu bytes, expected %zu\n", delivered, sizeof(luma));
    return observed == luma && delivered == sizeof(luma);
}

static bool testPlanes(void) {
    OFWFrameTarget *target = [delegateClass() new];
    if (!target) {
        return false;
    }
    target->deliver = inspect;
    if (!separatePlanes(target)) {
        return false;
    }
    observed = NULL;
    copyLuma(target, (CVImageBufferRef)CFSTR("wrong type"));
    return observed == NULL;
}

@interface TestDevice : NSObject
@property(copy) NSString *uniqueID;
@property(copy) NSString *localizedName;
@property NSInteger position;
@end
@implementation TestDevice
@end

static bool inspectDevice(void *context, const char *key, size_t length, const char *name,
                          size_t nameLength, NSInteger position) {
    size_t *count = context;
    *count += 1;
    return length == 3 && !memcmp(key, "usb", length) && position == 1 &&
           nameLength == strlen("Cámara") && !memcmp(name, "Cámara", nameLength);
}

static bool testListing(void) {
    TestDevice *valid = [TestDevice new];
    valid.uniqueID = @"usb";
    valid.localizedName = @"Cámara";
    valid.position = 1;
    TestDevice *bad = [TestDevice new];
    bad.uniqueID = @"bad";
    bad.localizedName = [@"界" stringByPaddingToLength:500 withString:@"界" startingAtIndex:0];
    NSMutableArray *items = [NSMutableArray arrayWithObjects:bad, NSNull.null, nil];
    for (size_t i = 0; i < 100; ++i) {
        [items addObject:valid];
    }
    size_t count = 0;
    bool ok = visitDevices(items, &count, inspectDevice);
    printf("Visited %zu valid entries within a 64-device cap, expected 62\n", count);
    return ok && count == 62;
}

int main(void) {
    @autoreleasepool {
        return testPlanes() && testListing() ? EXIT_SUCCESS : EXIT_FAILURE;
    }
}
