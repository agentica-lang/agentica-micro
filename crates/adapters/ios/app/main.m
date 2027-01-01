// The app: a screen for the program of the bundle (`program.agcb`).
#import <CoreText/CoreText.h>
#import <ImageIO/ImageIO.h>
#import <QuartzCore/CAMetalLayer.h>
#import <UIKit/UIKit.h>

// `src/app.rs` has the other side.
void micro_ios_start(const uint8_t *program, size_t length, const char *assets, const char *kept, void *layer,
                     float width, float height, float density);
void micro_ios_touch(size_t kind, int64_t pointer, float x, float y);
void micro_ios_resize(float width, float height);
void micro_ios_hide(bool hidden);

// `Bounds` in `src/letters.rs`.
struct Bounds {
    double left, bottom, width, height, advance;
};

// The pixels in a point, set once before the program starts.
static CGFloat density;

static NSString *words(const uint8_t *text, size_t length) {
    return [[NSString alloc] initWithBytes:text length:length encoding:NSUTF8StringEncoding];
}

// The letters of the system, in points and in the color of the context, for a
// size in pixels: small letters have wider shapes than large ones. The caller
// releases it. No other thread has it, as Core Text asks.
static CTLineRef CF_RETURNS_RETAINED line(const uint8_t *text, size_t length, float size) {
    NSString *letters = words(text, length);
    CTFontRef font = CTFontCreateUIFontForLanguage(kCTFontUIFontSystem, size / density, NULL);
    if (!letters || !font) {
        if (font) CFRelease(font);
        return NULL;
    }
    NSDictionary *look = @{
        (__bridge NSString *)kCTFontAttributeName : (__bridge id)font,
        (__bridge NSString *)kCTForegroundColorFromContextAttributeName : @YES,
    };
    CFRelease(font);
    NSAttributedString *string = [[NSAttributedString alloc] initWithString:letters attributes:look];
    return CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)string);
}

bool micro_ios_measure(const uint8_t *text, size_t length, float size, struct Bounds *bounds) {
    @autoreleasepool {
        CTLineRef letters = line(text, length, size);
        if (!letters) return false;
        CGRect box = CTLineGetBoundsWithOptions(letters, kCTLineBoundsUseGlyphPathBounds);
        double advance = CTLineGetTypographicBounds(letters, NULL, NULL, NULL);
        CFRelease(letters);
        box = CGRectApplyAffineTransform(box, CGAffineTransformMakeScale(density, density));
        *bounds = (struct Bounds){box.origin.x, box.origin.y, box.size.width, box.size.height, advance * density};
        return true;
    }
}

bool micro_ios_write(const uint8_t *text, size_t length, float size, uint32_t color, int32_t left, int32_t top,
                     size_t width, size_t height, uint32_t *pixels) {
    @autoreleasepool {
        CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        // Words of 0xAARRGGBB, with the alpha in the colors.
        CGContextRef context = CGBitmapContextCreate(pixels, width, height, 8, width * 4, space,
                                                     kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Host);
        CTLineRef letters = context ? line(text, length, size) : NULL;
        if (letters) {
            CGFloat channels[] = {(color >> 16 & 0xFF) / 255.0, (color >> 8 & 0xFF) / 255.0, (color & 0xFF) / 255.0, 1};
            CGContextSetFillColorSpace(context, space);
            CGContextSetFillColor(context, channels);
            CGContextSetShouldSmoothFonts(context, false);
            CGContextScaleCTM(context, density, density);
            CGContextSetTextPosition(context, -left / density, ((CGFloat)height + top) / density);
            CTLineDraw(letters, context);
            CFRelease(letters);
        }
        CGContextRelease(context);
        CGColorSpaceRelease(space);
        return letters != NULL;
    }
}

// The PNG in words of 0xAARRGGBB of sRGB, with the alpha in the colors: Image I/O
// gives most of them so. It is a file, or with no name there the bytes of `png`.
// False when nothing of it decodes.
bool micro_ios_picture(const char *file, const uint8_t *png, size_t length, size_t width, size_t height,
                       uint32_t *pixels) {
    @autoreleasepool {
        CGImageSourceRef source;
        if (file) {
            NSURL *place = [NSURL fileURLWithFileSystemRepresentation:file isDirectory:NO relativeToURL:nil];
            source = CGImageSourceCreateWithURL((__bridge CFURLRef)place, NULL);
        } else {
            NSData *bytes = [NSData dataWithBytes:png length:length];
            source = CGImageSourceCreateWithData((__bridge CFDataRef)bytes, NULL);
        }
        // Two copies of the pixels are enough: the decoded ones and `pixels`.
        NSDictionary *once = @{(__bridge NSString *)kCGImageSourceShouldCache : @NO};
        CGImageRef image = source ? CGImageSourceCreateImageAtIndex(source, 0, (__bridge CFDictionaryRef)once) : NULL;
        if (source) CFRelease(source);
        // Only this tells that there are no pixels: it would be drawn clear, with
        // no error.
        CFDataRef data = image ? CGDataProviderCopyData(CGImageGetDataProvider(image)) : NULL;
        bool found = data && CGImageGetWidth(image) == width && CGImageGetHeight(image) == height;
        if (data) CFRelease(data);
        if (found) {
            CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
            CGContextRef context = CGBitmapContextCreate(pixels, width, height, 8, width * 4, space,
                                                         kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Host);
            found = context != NULL;
            if (found) {
                CGContextSetBlendMode(context, kCGBlendModeCopy);
                CGContextDrawImage(context, CGRectMake(0, 0, width, height), image);
            }
            CGContextRelease(context);
            CGColorSpaceRelease(space);
        }
        CGImageRelease(image);
        return found;
    }
}

// The window of the program, which iOS may show in one scene after another.
static UIWindow *only;

// So many whole characters as fit, and how many bytes they take.
static int32_t give(NSString *text, uint8_t *out, size_t length) {
    NSUInteger used = 0;
    [text getBytes:out
             maxLength:length
            usedLength:&used
              encoding:NSUTF8StringEncoding
               options:NSStringEncodingConversionAllowLossy
                 range:NSMakeRange(0, text.length)
        remainingRange:NULL];
    return (int32_t)used;
}

void micro_ios_open_url(const uint8_t *text, size_t length) {
    @autoreleasepool {
        NSURL *url = [NSURL URLWithString:words(text, length)];
        if (!url) {
            fprintf(stderr, "ios: a link is no URL\n");
            return;
        }
        dispatch_async(dispatch_get_main_queue(), ^{
            [UIApplication.sharedApplication openURL:url
                                             options:@{}
                                   completionHandler:^(BOOL opened) {
                                       fprintf(stderr, opened ? "ios: a link opens\n" : "ios: no app opens the link\n");
                                   }];
        });
    }
}

// Nothing when one is open already, or the app is hidden. UIKit may open it a
// little later, and has no `presentedViewController` until then, but still has
// one while it closes.
void micro_ios_share_text(const uint8_t *text, size_t length) {
    @autoreleasepool {
        NSString *shared = words(text, length);
        dispatch_async(dispatch_get_main_queue(), ^{
            static BOOL open;
            UIViewController *screen = only.rootViewController;
            if (open || screen.presentedViewController ||
                only.windowScene.activationState == UISceneActivationStateBackground) return;
            open = YES;
            UIActivityViewController *sheet = [[UIActivityViewController alloc] initWithActivityItems:@[ shared ]
                                                                                applicationActivities:nil];
            sheet.completionWithItemsHandler = ^(UIActivityType type, BOOL done, NSArray *items, NSError *error) {
                open = NO;
                fprintf(stderr, "ios: a share sheet closes\n");
            };
            [screen presentViewController:sheet animated:YES completion:nil];
        });
    }
}

// Left when the app is active for the first time.
static dispatch_group_t inactive;
// How often the app came to the front.
static _Atomic int returns;
// The change of the clipboard that was read last, on the thread of the program.
static NSInteger seen = -1;

// The class of the clipboard is of no thread, unlike a view. What the program
// reads next is this, also while the count of changes is late.
void micro_ios_clipboard_set(const uint8_t *text, size_t length) {
    @autoreleasepool {
        UIPasteboard.generalPasteboard.string = words(text, length);
        seen = -1;
    }
}

// For a text of another app iOS asks the user, and this waits for the answer, so
// it is not for the main thread. A program may ask in each frame, so a text that
// iOS did not give is asked for again only once the app was hidden, as nothing
// tells a "no" from a failure. iOS may not ask before the app is active.
int32_t micro_ios_clipboard_get(uint8_t *out, size_t length) {
    static NSString *text;
    static int asked;
    @autoreleasepool {
        if (dispatch_group_wait(inactive, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC))) return -1;
        UIPasteboard *clipboard = UIPasteboard.generalPasteboard;
        if (!clipboard.hasStrings) {
            text = nil;
            seen = -1;
            return -1;
        }
        NSInteger change = clipboard.changeCount;
        if (change != seen || (!text && asked != returns)) {
            text = clipboard.string;
            seen = change;
            asked = returns;
        }
        return text ? give(text, out, length) : -1;
    }
}

int32_t micro_ios_language(uint8_t *out, size_t length) {
    @autoreleasepool {
        NSString *first = NSLocale.preferredLanguages.firstObject;
        bool fits = first && [first lengthOfBytesUsingEncoding:NSUTF8StringEncoding] <= length;
        return fits ? give(first, out, length) : -1;
    }
}

// UIKit has only a tap, of no length.
void micro_ios_vibrate(void) {
    dispatch_async(dispatch_get_main_queue(), ^{
        [[[UIImpactFeedbackGenerator alloc] initWithStyle:UIImpactFeedbackStyleHeavy] impactOccurred];
    });
}

// Where `Store` keeps its files: iOS does not delete them by itself. Each takes
// the protection of its folder, which opens with the first unlock after a start
// of the phone. As on Android the backup leaves them out.
static NSString *kept(void) {
    NSFileManager *files = NSFileManager.defaultManager;
    NSURL *support = [files URLsForDirectory:NSApplicationSupportDirectory inDomains:NSUserDomainMask].firstObject;
    NSURL *folder = [support URLByAppendingPathComponent:@"store" isDirectory:YES];
    NSDictionary *protection = @{NSFileProtectionKey : NSFileProtectionCompleteUntilFirstUserAuthentication};
    NSError *error;
    if (![files createDirectoryAtURL:folder withIntermediateDirectories:YES attributes:protection error:&error] ||
        ![folder setResourceValue:@YES forKey:NSURLIsExcludedFromBackupKey error:&error]) {
        fprintf(stderr, "ios: the folder of Store: %s\n", error.localizedDescription.UTF8String);
    }
    return folder.path;
}

@interface Screen : UIView
@end

@implementation Screen {
    BOOL started;
}

+ (Class)layerClass {
    return CAMetalLayer.class;
}

- (void)layoutSubviews {
    [super layoutSubviews];
    CGSize size = self.bounds.size;
    if (size.width == 0 || !self.window) return;
    if (started) {
        // MoltenVK sets another one with each swapchain, which stretches. Until
        // there is a new picture, and for good once the program is over, the
        // old one stays whole, with black around.
        self.layer.contentsGravity = kCAGravityResizeAspect;
        micro_ios_resize(size.width, size.height);
        return;
    }
    started = YES;
    self.multipleTouchEnabled = YES;
    NSString *path = [NSBundle.mainBundle pathForResource:@"program" ofType:@"agcb"];
    NSData *program = [NSData dataWithContentsOfFile:path];
    if (program.length == 0) {
        fprintf(stderr, "ios: the app has no program.agcb, or an empty one\n");
        return;
    }
    density = self.traitCollection.displayScale;
    CAMetalLayer *layer = (CAMetalLayer *)self.layer;
    layer.contentsScale = density;
    NSString *assets = [NSBundle.mainBundle.bundlePath stringByAppendingPathComponent:@"assets"];
    // Retained and never let go, as the renderer may use it until the end.
    micro_ios_start(program.bytes, program.length, assets.fileSystemRepresentation, kept().fileSystemRepresentation,
                    (void *)CFBridgingRetain(layer), size.width, size.height, density);
    // Its scene said so before there was a program.
    if (self.window.windowScene.activationState == UISceneActivationStateBackground) micro_ios_hide(true);
}

- (void)send:(NSSet<UITouch *> *)touches kind:(size_t)kind {
    for (UITouch *touch in touches) {
        CGPoint at = [touch locationInView:self];
        // It is the same object until the finger is up.
        micro_ios_touch(kind, (int64_t)(__bridge void *)touch, at.x, at.y);
    }
}

- (void)touchesBegan:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    [self send:touches kind:0];
}

- (void)touchesMoved:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    [self send:touches kind:1];
}

- (void)touchesEnded:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    [self send:touches kind:2];
}

- (void)touchesCancelled:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    [self send:touches kind:3];
}

@end

// The screen is all of the program, also under the camera, as on Android 15 and
// later.
@interface ScreenController : UIViewController
@end

@implementation ScreenController

- (void)loadView {
    self.view = [Screen new];
    self.view.backgroundColor = UIColor.blackColor;
}

- (BOOL)prefersStatusBarHidden {
    return YES;
}

- (BOOL)prefersHomeIndicatorAutoHidden {
    return YES;
}

@end

@interface SceneDelegate : UIResponder <UIWindowSceneDelegate>
@property(nonatomic, strong) UIWindow *window;
@end

@implementation SceneDelegate

- (void)scene:(UIScene *)scene willConnectToSession:(UISceneSession *)session options:(UISceneConnectionOptions *)options {
    // iOS may drop a hidden scene and connect another one later: the window
    // goes there, with the program that runs in it.
    if (!only) {
        only = [[UIWindow alloc] initWithWindowScene:(UIWindowScene *)scene];
        only.rootViewController = [ScreenController new];
    }
    only.windowScene = (UIWindowScene *)scene;
    self.window = only;
    [only makeKeyAndVisible];
}

// Before it returns, as then iOS takes the GPU away.
- (void)sceneDidEnterBackground:(UIScene *)scene {
    micro_ios_hide(true);
}

- (void)sceneWillEnterForeground:(UIScene *)scene {
    returns++;
}

// Apple asks to use the GPU again from here on, not before.
- (void)sceneDidBecomeActive:(UIScene *)scene {
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        dispatch_group_leave(inactive);
    });
    micro_ios_hide(false);
}

@end

@interface App : UIResponder <UIApplicationDelegate>
@end

@implementation App
@end

int main(int argc, char **argv) {
#if TARGET_OS_SIMULATOR
    // The Metal of the simulator stops the app when MoltenVK uses one.
    setenv("MVK_CONFIG_USE_METAL_ARGUMENT_BUFFERS", "0", 1);
#endif
    inactive = dispatch_group_create();
    dispatch_group_enter(inactive);
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil, NSStringFromClass(App.class));
    }
}
