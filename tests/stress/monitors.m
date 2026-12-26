// Monitors for a Mac that can be plugged in and unplugged.
//
//     clang -fobjc-arc -framework Foundation -framework CoreGraphics monitors.m -o monitors
//
// Reads a command a line and answers each with the monitors there are, as JSON:
//
//     list
//     plug <product number> <x> <y> <width> <height>
//     unplug <product number>
//
// The monitors are CoreGraphics' own virtual ones. They have been part of macOS
// for years without being documented; Chromium tests with them as well. To every
// program they are real: letting go of one is what pulling its cable is. They
// go when this process does.

#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>

@interface CGVirtualDisplayMode : NSObject
- (instancetype)initWithWidth:(uint32_t)width height:(uint32_t)height refreshRate:(double)rate;
@end

@interface CGVirtualDisplaySettings : NSObject
@property(nonatomic) uint32_t hiDPI;
@property(nonatomic, strong) NSArray<CGVirtualDisplayMode *> *modes;
@end

@interface CGVirtualDisplayDescriptor : NSObject
@property(nonatomic, strong) dispatch_queue_t queue;
@property(nonatomic, strong) NSString *name;
@property(nonatomic) uint32_t maxPixelsWide;
@property(nonatomic) uint32_t maxPixelsHigh;
@property(nonatomic) CGSize sizeInMillimeters;
@property(nonatomic) uint32_t vendorID;
@property(nonatomic) uint32_t productID;
@property(nonatomic) uint32_t serialNum;
@end

@interface CGVirtualDisplay : NSObject
@property(nonatomic, readonly) uint32_t displayID;
- (instancetype)initWithDescriptor:(CGVirtualDisplayDescriptor *)descriptor;
- (BOOL)applySettings:(CGVirtualDisplaySettings *)settings;
@end

static NSMutableDictionary<NSNumber *, CGVirtualDisplay *> *plugged;

static void say(NSDictionary *what) {
    NSData *json = [NSJSONSerialization dataWithJSONObject:what options:0 error:nil];
    fwrite(json.bytes, 1, json.length, stdout);
    fputc('\n', stdout);
    fflush(stdout);
}

static NSDictionary *monitorsAsSeenHere(void) {
    CGDirectDisplayID ids[16];
    uint32_t count = 0;
    CGGetActiveDisplayList(16, ids, &count);
    NSMutableArray *found = [NSMutableArray array];
    for (uint32_t i = 0; i < count; i++) {
        CGRect place = CGDisplayBounds(ids[i]);
        [found addObject:@{
            // What tao calls it, and so Cantara.
            @"name" : [NSString stringWithFormat:@"Monitor #%u", CGDisplayModelNumber(ids[i])],
            @"main" : @((BOOL)CGDisplayIsMain(ids[i])),
            @"place" : @[
                @(place.origin.x), @(place.origin.y), @(place.size.width), @(place.size.height)
            ],
        }];
    }
    return @{@"monitors" : found};
}

/// Asked in a new process each time. What one process is told of the monitors
/// may be as old as the last change it made to them itself.
static NSDictionary *monitors(void) {
    NSTask *task = [NSTask new];
    task.executableURL = NSBundle.mainBundle.executableURL;
    task.arguments = @[ @"--list" ];
    NSPipe *said = [NSPipe pipe];
    task.standardOutput = said;
    if (![task launchAndReturnError:nil]) return @{@"monitors" : @[]};
    NSData *json = [said.fileHandleForReading readDataToEndOfFile];
    [task waitUntilExit];
    return [NSJSONSerialization JSONObjectWithData:json options:0 error:nil] ?: @{@"monitors" : @[]};
}

static BOOL isThere(uint32_t product) {
    NSString *name = [NSString stringWithFormat:@"Monitor #%u", product];
    return [[monitors()[@"monitors"] valueForKey:@"name"] containsObject:name];
}

static NSString *plug(uint32_t product, int x, int y, uint32_t width, uint32_t height) {
    CGVirtualDisplayDescriptor *descriptor = [CGVirtualDisplayDescriptor new];
    descriptor.queue = dispatch_get_main_queue();
    descriptor.name = [NSString stringWithFormat:@"Stress %u", product];
    descriptor.maxPixelsWide = width;
    descriptor.maxPixelsHigh = height;
    descriptor.sizeInMillimeters = CGSizeMake(width * 0.25, height * 0.25);
    descriptor.vendorID = 0xCA47;
    descriptor.productID = product;
    descriptor.serialNum = product;
    CGVirtualDisplay *display = [[CGVirtualDisplay alloc] initWithDescriptor:descriptor];
    if (!display) return @"macOS made no virtual monitor";

    CGVirtualDisplaySettings *settings = [CGVirtualDisplaySettings new];
    settings.hiDPI = 0;
    settings.modes = @[ [[CGVirtualDisplayMode alloc] initWithWidth:width height:height refreshRate:60] ];
    if (![display applySettings:settings]) return @"macOS did not take the size of the monitor";
    plugged[@(product)] = display;

    CGDisplayConfigRef change;
    for (int tries = 0; tries < 50; tries++) {
        if (CGDisplayIsActive(display.displayID) && CGBeginDisplayConfiguration(&change) == kCGErrorSuccess) {
            CGConfigureDisplayOrigin(change, display.displayID, x, y);
            if (CGCompleteDisplayConfiguration(change, kCGConfigureForSession) == kCGErrorSuccess && isThere(product)) return nil;
        }
        [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.1]];
    }
    return @"the monitor did not come up";
}

static NSString *unplug(uint32_t product) {
    @autoreleasepool {
        [plugged removeObjectForKey:@(product)];
    }
    // It goes a moment later.
    for (int tries = 0; tries < 100 && isThere(product); tries++) {
        [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.05]];
    }
    return isThere(product) ? @"the monitor did not go" : nil;
}

static void obey(NSString *line) {
    unsigned product = 0, width = 0, height = 0;
    int x = 0, y = 0;
    NSString *failure = nil;
    if (sscanf(line.UTF8String, "plug %u %d %d %u %u", &product, &x, &y, &width, &height) == 5) {
        failure = plug(product, x, y, width, height);
    } else if (sscanf(line.UTF8String, "unplug %u", &product) == 1) {
        failure = unplug(product);
    } else if (![line isEqualToString:@"list"]) {
        failure = [@"no such command: " stringByAppendingString:line];
    }
    say(failure ? @{@"error" : failure} : monitors());
}

int main(int count, char **arguments) {
    if (count > 1 && strcmp(arguments[1], "--list") == 0) {
        say(monitorsAsSeenHere());
        return 0;
    }
    plugged = [NSMutableDictionary dictionary];
    [NSThread detachNewThreadWithBlock:^{
        char line[256];
        while (fgets(line, sizeof line, stdin)) {
            NSString *command = [@(line) stringByTrimmingCharactersInSet:NSCharacterSet.newlineCharacterSet];
            // On the run loop and not in the main queue. What obeys waits for
            // macOS, which has things to say in that queue meanwhile.
            dispatch_semaphore_t obeyed = dispatch_semaphore_create(0);
            CFRunLoopPerformBlock(CFRunLoopGetMain(), kCFRunLoopDefaultMode, ^{
                obey(command);
                dispatch_semaphore_signal(obeyed);
            });
            CFRunLoopWakeUp(CFRunLoopGetMain());
            dispatch_semaphore_wait(obeyed, DISPATCH_TIME_FOREVER);
        }
        exit(0);
    }];
    // Something for the loop to wait for, or it returns at once.
    [NSRunLoop.mainRunLoop addPort:[NSMachPort port] forMode:NSDefaultRunLoopMode];
    [NSRunLoop.mainRunLoop run];
    return 0;
}
