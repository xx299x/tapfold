// System interfaces for the macOS build. All persisted state lives in Rust.
#import <Cocoa/Cocoa.h>
#import <ApplicationServices/ApplicationServices.h>
#import <GameController/GameController.h>
#import <IOKit/hidsystem/IOHIDLib.h>
#import <IOKit/hidsystem/IOHIDParameter.h>

typedef bool (*Handler)(void *, uint16_t, bool, bool, uint32_t);
typedef struct {
    CFMachPortRef port;
    CFRunLoopSourceRef source;
    Handler handler;
    void *state;
    bool failed;
    bool capsDown;
    bool capsLocked;
    io_connect_t hid;
} Tap;
static const int64_t marker = 0x546170466f6c64;

// macOS can update the hardware lock before the session tap receives the
// event. Undo that side effect for a layer chord or a custom tap only.
static void restoreCaps(Tap *tap) {
    bool locked;
    if (tap->hid && IOHIDGetModifierLockState(tap->hid, kIOHIDCapsLockState, &locked) == KERN_SUCCESS
        && locked != tap->capsLocked) {
        IOHIDSetModifierLockState(tap->hid, kIOHIDCapsLockState, tap->capsLocked);
    }
}

static CGEventRef dispatchInput(CGEventTapProxy proxy, CGEventType type, CGEventRef event, void *info) {
    Tap *tap = info;
    if (type == kCGEventTapDisabledByTimeout || type == kCGEventTapDisabledByUserInput) {
        tap->failed = true;
        return event;
    }
    if (tap->failed || !event || CGEventGetIntegerValueField(event, kCGEventSourceUserData) == marker) return event;
    bool mouse = type == kCGEventOtherMouseDown || type == kCGEventOtherMouseUp;
    uint16_t key = CGEventGetIntegerValueField(event, mouse ? kCGMouseEventButtonNumber : kCGKeyboardEventKeycode);
    bool down = type == kCGEventKeyDown || type == kCGEventOtherMouseDown;
    if (type == kCGEventFlagsChanged) {
        if (key == 57) down = tap->capsDown = !tap->capsDown;
        else down = CGEventSourceKeyState(kCGEventSourceStateHIDSystemState, key);
    }
    bool repeat = !mouse && CGEventGetIntegerValueField(event, kCGKeyboardEventAutorepeat);
    uint32_t flags = CGEventGetFlags(event) & 0x1e0000;
    bool consumed = tap->handler(tap->state, key, down, repeat, flags);
    if (!mouse && key == 57) {
        if (!down && consumed) restoreCaps(tap);
        if (!consumed) tap->capsLocked = (CGEventGetFlags(event) & kCGEventFlagMaskAlphaShift) != 0;
    } else if (!mouse && !consumed) {
        CGEventFlags current = CGEventGetFlags(event);
        if (tap->capsDown) {
            // An unmapped letter during a hold uses the pre-press state.
            CGEventSetFlags(event, tap->capsLocked ? current | kCGEventFlagMaskAlphaShift
                                                  : current & ~kCGEventFlagMaskAlphaShift);
        } else {
            tap->capsLocked = (current & kCGEventFlagMaskAlphaShift) != 0;
        }
    }
    return consumed ? NULL : event;
}

void *tf_open(bool mouse, Handler handler, void *state) {
    @autoreleasepool {
        if (!AXIsProcessTrusted()) return NULL;
        Tap *tap = calloc(1, sizeof(Tap));
        if (!tap) return NULL;
        tap->handler = handler;
        tap->state = state;
        CGEventMask mask = mouse ?
            CGEventMaskBit(kCGEventOtherMouseDown) | CGEventMaskBit(kCGEventOtherMouseUp) :
            CGEventMaskBit(kCGEventKeyDown) | CGEventMaskBit(kCGEventKeyUp) | CGEventMaskBit(kCGEventFlagsChanged);
        tap->port = CGEventTapCreate(kCGSessionEventTap, kCGHeadInsertEventTap,
            kCGEventTapOptionDefault, mask, dispatchInput, tap);
        if (!tap->port) { free(tap); return NULL; }
        tap->source = CFMachPortCreateRunLoopSource(NULL, tap->port, 0);
        if (!tap->source) { CFRelease(tap->port); free(tap); return NULL; }
        if (!mouse) {
            tap->capsLocked = (CGEventSourceFlagsState(kCGEventSourceStateHIDSystemState) & kCGEventFlagMaskAlphaShift) != 0;
            io_service_t service = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("IOHIDSystem"));
            if (service) {
                io_connect_t handle = IO_OBJECT_NULL;
                if (IOServiceOpen(service, mach_task_self(), kIOHIDParamConnectType, &handle) == KERN_SUCCESS)
                    tap->hid = handle;
                IOObjectRelease(service);
            }
        }
        CFRunLoopAddSource(CFRunLoopGetCurrent(), tap->source, kCFRunLoopDefaultMode);
        CGEventTapEnable(tap->port, true);
        return tap;
    }
}
bool tf_tick(Tap *tap, double timeout) {
    @autoreleasepool {
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, timeout, false);
        return !tap->failed && CGEventTapIsEnabled(tap->port);
    }
}
void tf_close(Tap *tap) {
    CFRunLoopRemoveSource(CFRunLoopGetCurrent(), tap->source, kCFRunLoopDefaultMode);
    CFMachPortInvalidate(tap->port);
    if (tap->capsDown) restoreCaps(tap);
    if (tap->hid) IOServiceClose(tap->hid);
    CFRelease(tap->source);
    CFRelease(tap->port);
    free(tap);
}
static void post(CGEventRef e) {
    if (!e) return;
    CGEventSetIntegerValueField(e, kCGEventSourceUserData, marker);
    CGEventPost(kCGSessionEventTap, e);
    CFRelease(e);
}
void tf_key(uint16_t code, bool down, uint32_t flags) {
    CGEventRef event = CGEventCreateKeyboardEvent(NULL, code, down);
    if (!event) return;
    CGEventSetFlags(event, flags);
    post(event);
}
void tf_pointer(int kind, int x, int y) {
    if (kind == 1) {
        post(CGEventCreateScrollWheelEvent(NULL, kCGScrollEventUnitLine, 2, y, x));
        return;
    }
    CGEventRef e = CGEventCreate(NULL);
    if (!e) return;
    CGPoint p = CGEventGetLocation(e);
    CFRelease(e);
    if (!kind) {
        p.x += x; p.y += y;
        post(CGEventCreateMouseEvent(NULL, kCGEventMouseMoved, p, kCGMouseButtonLeft));
    } else if (kind == 2) {
        post(CGEventCreateMouseEvent(NULL, x ? kCGEventLeftMouseDown : kCGEventLeftMouseUp, p, kCGMouseButtonLeft));
    } else {
        post(CGEventCreateMouseEvent(NULL, x ? kCGEventRightMouseDown : kCGEventRightMouseUp, p, kCGMouseButtonRight));
    }
}
void tf_media(int code) {
    @autoreleasepool {
        for (int state = 10; state <= 11; ++state) {
            NSEvent *event = [NSEvent otherEventWithType:NSEventTypeSystemDefined location:NSZeroPoint
                modifierFlags:(state << 8) timestamp:0 windowNumber:0 context:nil subtype:8
                data1:(code << 16) | (state << 8) data2:-1];
            if (event.CGEvent) post(CGEventCreateCopy(event.CGEvent));
        }
    }
}

int tf_pad(int index, float *values) {
    @autoreleasepool {
        NSArray<GCController *> *controllers = GCController.controllers;
        if (index < 0 || index >= controllers.count) return -1;
        GCExtendedGamepad *g = controllers[index].extendedGamepad;
        if (!g) return -1;
        values[0]=g.leftThumbstick.xAxis.value; values[1]=-g.leftThumbstick.yAxis.value;
        values[2]=g.rightThumbstick.xAxis.value; values[3]=-g.rightThumbstick.yAxis.value;
        values[4]=g.leftTrigger.value; values[5]=g.rightTrigger.value;
        GCControllerButtonInput *buttons[] = {
            g.leftShoulder, g.rightShoulder, g.buttonA, g.buttonB, g.buttonX, g.buttonY,
            g.dpad.up, g.dpad.down, g.dpad.left, g.dpad.right,
            g.leftThumbstickButton, g.rightThumbstickButton, g.buttonMenu, g.buttonOptions
        };
        int mask=0;
        for (int i=0; i<14; ++i) if (buttons[i].isPressed) mask |= 1 << i;
        return mask;
    }
}

static id attr(AXUIElementRef element, CFStringRef name) {
    CFTypeRef result = NULL;
    if (!element || AXUIElementCopyAttributeValue(element, name, &result) != kAXErrorSuccess) return nil;
    return CFBridgingRelease(result);
}
static NSString *windowID(NSRunningApplication *app, AXUIElementRef window) {
    return [NSString stringWithFormat:@"%x:%lx",app.processIdentifier,window ? CFHash(window) : 0UL];
}
char *tf_apps(bool focused, bool full) {
    @autoreleasepool {
        NSWorkspace *ws = NSWorkspace.sharedWorkspace;
        NSMutableArray *rows = [NSMutableArray array];
        NSRunningApplication *front = ws.frontmostApplication;
        NSArray *apps = focused ? (front ? @[front] : @[]) : ws.runningApplications;
        for (NSRunningApplication *app in apps) {
            NSString *path = app.bundleURL.path;
            if (!path || app.activationPolicy != NSApplicationActivationPolicyRegular) continue;
            AXUIElementRef root = AXUIElementCreateApplication(app.processIdentifier);
            AXUIElementSetMessagingTimeout(root, 0.08);
            id active = attr(root, kAXFocusedWindowAttribute);
            NSArray *windows = focused && active ? @[active] : attr(root, kAXWindowsAttribute);
            CFRelease(root);
            if (!windows.count && !full) windows = @[NSNull.null];
            for (id obj in windows) {
                AXUIElementRef win = obj == NSNull.null ? NULL : (__bridge AXUIElementRef)obj;
                if (full && ![attr(win, CFSTR("AXFullScreen")) boolValue]) continue;
                [rows addObject:@{@"id":windowID(app,win),@"desktop":path,
                    @"title":full ? @"" : (attr(win,kAXTitleAttribute) ?: app.localizedName ?: @"")}];
            }
        }
        NSData *bytes = [NSJSONSerialization dataWithJSONObject:rows options:0 error:nil];
        return bytes ? strdup([[NSString alloc] initWithData:bytes encoding:NSUTF8StringEncoding].UTF8String) : NULL;
    }
}
bool tf_activate(const char *path, int mode, const char *filter, const char *pinned) {
    @autoreleasepool {
        NSString *file = @(path), *title = @(filter), *target = @(pinned);
        NSWorkspace *ws = NSWorkspace.sharedWorkspace;
        for (NSRunningApplication *app in ws.runningApplications) {
            if (![app.bundleURL.path isEqualToString:file]) continue;
            AXUIElementRef root = AXUIElementCreateApplication(app.processIdentifier);
            NSArray *windows = attr(root, kAXWindowsAttribute);
            id active = attr(root, kAXFocusedWindowAttribute);
            CFRelease(root);
            id selected = nil;
            for (id obj in windows) {
                AXUIElementRef w = (__bridge AXUIElementRef)obj;
                if (title.length && ![attr(w,kAXTitleAttribute) localizedCaseInsensitiveContainsString:title]) continue;
                if (target.length && [target isEqual:windowID(app,w)]) {selected=obj; break;}
                if (!selected || (mode == 2 && app.active && ![active isEqual:obj])) selected=obj;
            }
            if (!selected && title.length) return false;
            AXUIElementRef w = (__bridge AXUIElementRef)selected;
            if (w && mode == 1 && app.active && [active isEqual:selected]) {
                return AXUIElementSetAttributeValue(w,kAXMinimizedAttribute,kCFBooleanTrue)==kAXErrorSuccess;
            }
            if (w) AXUIElementSetAttributeValue(w,kAXMinimizedAttribute,kCFBooleanFalse);
            bool ok = [app activateWithOptions:NSApplicationActivateIgnoringOtherApps];
            if (w) AXUIElementPerformAction(w,kAXRaiseAction);
            return ok;
        }
        return [ws openURL:[NSURL fileURLWithPath:file]];
    }
}
uint8_t *tf_icon(const char *path, size_t *size) {
    @autoreleasepool {
        NSImage *icon = [NSWorkspace.sharedWorkspace iconForFile:@(path)];
        NSBitmapImageRep *rep = [NSBitmapImageRep imageRepWithData:icon.TIFFRepresentation];
        NSData *png = [rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
        if (!png.length) return NULL;
        *size = png.length;
        uint8_t *out = malloc(*size);
        if (out) memcpy(out,png.bytes,*size);
        return out;
    }
}
void tf_free(void *p) { free(p); }
