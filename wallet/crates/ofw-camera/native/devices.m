// Keep Objective-C exceptions and autoreleased strings on this side of the ABI.
#import <AVFoundation/AVFoundation.h>
#include <stdbool.h>
#import "camera_limits.h"

typedef bool (*Visit)(void *, const char *, size_t, const char *, size_t, NSInteger);

// Older SDKs only declare the original external camera type.
static void addExternalTypes(NSMutableArray *types) API_AVAILABLE(macos(10.15)) {
#if defined(__MAC_14_0) && __MAC_OS_X_VERSION_MAX_ALLOWED >= __MAC_14_0
    if (@available(macOS 14.0, *)) {
        [types addObject:AVCaptureDeviceTypeExternal];
        [types addObject:AVCaptureDeviceTypeContinuityCamera];
        return;
    }
#endif
#if !defined(__MAC_14_0) || __MAC_OS_X_VERSION_MIN_REQUIRED < __MAC_14_0
    [types addObject:AVCaptureDeviceTypeExternalUnknown];
#endif
}

static NSArray<AVCaptureDevice *> *videoDevices(void) {
    if (@available(macOS 10.15, *)) {
        NSMutableArray *types = [NSMutableArray arrayWithObject:AVCaptureDeviceTypeBuiltInWideAngleCamera];
        addExternalTypes(types);
#if defined(__MAC_13_0) && __MAC_OS_X_VERSION_MAX_ALLOWED >= __MAC_13_0
        if (@available(macOS 13.0, *)) {
            [types addObject:AVCaptureDeviceTypeDeskViewCamera];
        }
#endif
        return [AVCaptureDeviceDiscoverySession discoverySessionWithDeviceTypes:types
                                                                    mediaType:AVMediaTypeVideo
                                                                     position:AVCaptureDevicePositionUnspecified].devices;
    }
    return nil;
}

static bool copyText(NSString *text, char *bytes, NSUInteger *used) {
    NSUInteger length = text.length;
    if (length == 0 || length > MaxDeviceBytes) {
        return false;
    }
    NSRange remaining = NSMakeRange(0, length);
    BOOL ok = [text getBytes:bytes maxLength:MaxDeviceBytes usedLength:used
                    encoding:NSUTF8StringEncoding options:0 range:NSMakeRange(0, length)
              remainingRange:&remaining];
    return ok && !remaining.length && *used && *used <= MaxDeviceBytes;
}

static bool visitDevices(NSArray *devices, void *context, Visit visit) {
    NSUInteger count = MIN(devices.count, (NSUInteger)MaxDevices);
    for (NSUInteger index = 0; index < count; ++index) {
        @autoreleasepool {
            @try {
                AVCaptureDevice *device = devices[index];
                char key[MaxDeviceBytes], label[MaxDeviceBytes];
                NSUInteger keyLength = 0, labelLength = 0;
                if (copyText(device.uniqueID, key, &keyLength) &&
                    copyText(device.localizedName, label, &labelLength) &&
                    !visit(context, key, keyLength, label, labelLength, device.position)) {
                    return false;
                }
            } @catch (...) {
                // An unusable device must not hide later entries.
            }
        }
    }
    return devices != nil;
}

bool ofw_camera_devices(void *context, Visit visit) {
    @autoreleasepool {
        @try {
            return visitDevices(videoDevices(), context, visit);
        } @catch (...) {
            return false;
        }
    }
}

NSInteger ofw_camera_authorization(void) {
    @autoreleasepool {
        @try {
            if (@available(macOS 10.14, *)) {
                return [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeVideo];
            }
        } @catch (...) {}
        return -1;
    }
}

// macOS can terminate a host with no usage string, even after a previous grant.
bool ofw_camera_has_usage_description(void) {
    @autoreleasepool {
        @try {
            id reason = [NSBundle.mainBundle objectForInfoDictionaryKey:@"NSCameraUsageDescription"];
            if (![reason isKindOfClass:NSString.class]) {
                return false;
            }
            NSCharacterSet *spaces = NSCharacterSet.whitespaceAndNewlineCharacterSet;
            return [reason stringByTrimmingCharactersInSet:spaces].length != 0;
        } @catch (...) {
            return false;
        }
    }
}

NSInteger ofw_camera_request(void) {
    @autoreleasepool {
        @try {
            if (!ofw_camera_has_usage_description()) {
                return 0;
            }
            if (@available(macOS 10.14, *)) {
                [AVCaptureDevice requestAccessForMediaType:AVMediaTypeVideo
                                        completionHandler:^(BOOL granted) { (void)granted; }];
                return 1;
            }
        } @catch (...) {}
        return -1;
    }
}
