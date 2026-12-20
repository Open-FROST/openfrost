// Keep Objective-C exceptions and autoreleased strings on this side of the ABI.
#import <AVFoundation/AVFoundation.h>
#include <stdbool.h>

typedef bool (*Visit)(void *, const char *, size_t, const char *, size_t, NSInteger);

static NSArray<AVCaptureDevice *> *videoDevices(void) {
    if (@available(macOS 10.15, *)) {
        NSMutableArray *types = [NSMutableArray arrayWithObject:AVCaptureDeviceTypeBuiltInWideAngleCamera];
        if (@available(macOS 14.0, *)) {
            [types addObject:AVCaptureDeviceTypeExternal];
            [types addObject:AVCaptureDeviceTypeContinuityCamera];
        }
#if __MAC_OS_X_VERSION_MIN_REQUIRED < 140000
        else {
            [types addObject:AVCaptureDeviceTypeExternalUnknown];
        }
#endif
        if (@available(macOS 13.0, *)) {
            [types addObject:AVCaptureDeviceTypeDeskViewCamera];
        }
        return [AVCaptureDeviceDiscoverySession discoverySessionWithDeviceTypes:types
                                                                    mediaType:AVMediaTypeVideo
                                                                     position:AVCaptureDevicePositionUnspecified].devices;
    }
    return nil;
}

bool ofw_camera_devices(void *context, Visit visit) {
    @autoreleasepool {
        @try {
            NSArray *devices = videoDevices();
            for (AVCaptureDevice *device in devices) {
                NSString *uid = device.uniqueID;
                NSString *name = device.localizedName;
                const char *key = uid.UTF8String;
                const char *label = name.UTF8String;
                if (!key || !label ||
                    !visit(context, key, [uid lengthOfBytesUsingEncoding:NSUTF8StringEncoding],
                           label, [name lengthOfBytesUsingEncoding:NSUTF8StringEncoding],
                           device.position)) {
                    return false;
                }
            }
            return devices != nil;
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
