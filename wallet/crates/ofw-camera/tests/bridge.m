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

// Simulate both ends of a connection. The format list depends on the preset.
@interface TestConnection : NSObject
@property(copy) NSString *sessionPreset;
@property(copy) NSString *fullRangePreset;
@property BOOL connected;
@property NSUInteger queries;
@end

@implementation TestConnection
- (BOOL)canSetSessionPreset:(NSString *)preset {
    return [preset isEqual:AVCaptureSessionPreset1280x720] ||
           [preset isEqual:AVCaptureSessionPreset640x480];
}
- (BOOL)canAddOutput:(id)output {
    return output == self && !self.connected;
}
- (void)addOutput:(id)output {
    self.connected = output == self;
}
- (void)removeOutput:(id)output {
    if (output == self) {
        self.connected = NO;
    }
}
- (NSArray *)availableVideoCVPixelFormatTypes {
    ++_queries;
    if (self.connected && [self.sessionPreset isEqual:self.fullRangePreset]) {
        return @[@(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange)];
    }
    return @[@(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange)];
}
@end

static bool testPresets(void) {
    enum { BothSizes = 2 };
    TestConnection *fallback = [TestConnection new];
    fallback.fullRangePreset = AVCaptureSessionPreset640x480;
    bool ok = connectOutput((id)fallback, (id)fallback);
    printf("Tried %zu connected presets, expected %d\n", (size_t)fallback.queries, BothSizes);
    if (!ok || !fallback.connected || fallback.queries != BothSizes ||
        ![fallback.sessionPreset isEqual:fallback.fullRangePreset]) {
        return false;
    }
    TestConnection *preferred = [TestConnection new];
    preferred.fullRangePreset = AVCaptureSessionPreset1280x720;
    if (!connectOutput((id)preferred, (id)preferred) || preferred.queries != 1 ||
        ![preferred.sessionPreset isEqual:preferred.fullRangePreset]) {
        return false;
    }
    TestConnection *unsupported = [TestConnection new];
    return !connectOutput((id)unsupported, (id)unsupported) &&
           !unsupported.connected && unsupported.queries == BothSizes;
}

int main(void) {
    @autoreleasepool {
        return testPlanes() && testListing() && testPresets() ? EXIT_SUCCESS : EXIT_FAILURE;
    }
}
