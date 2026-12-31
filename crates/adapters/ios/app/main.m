// The app: a screen for the program of the bundle (`program.agcb`).
#import <QuartzCore/CAMetalLayer.h>
#import <UIKit/UIKit.h>

// `src/app.rs` has the other side.
void micro_ios_start(const uint8_t *program, size_t length, void *layer, float width, float height, float density);
void micro_ios_touch(size_t kind, int64_t pointer, float x, float y);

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
    if (started || size.width == 0 || !self.window) return;
    started = YES;
    self.multipleTouchEnabled = YES;
    NSString *path = [NSBundle.mainBundle pathForResource:@"program" ofType:@"agcb"];
    NSData *program = [NSData dataWithContentsOfFile:path];
    if (program.length == 0) {
        fprintf(stderr, "ios: the app has no program.agcb, or an empty one\n");
        return;
    }
    CGFloat density = self.traitCollection.displayScale;
    CAMetalLayer *layer = (CAMetalLayer *)self.layer;
    layer.contentsScale = density;
    layer.drawableSize = CGSizeMake(size.width * density, size.height * density);
    // Retained and never let go, as the renderer may use it until the end.
    micro_ios_start(program.bytes, program.length, (void *)CFBridgingRetain(layer),
                    size.width, size.height, density);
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

@interface SceneDelegate : UIResponder <UIWindowSceneDelegate>
@property(nonatomic, strong) UIWindow *window;
@end

@implementation SceneDelegate

- (void)scene:(UIScene *)scene willConnectToSession:(UISceneSession *)session options:(UISceneConnectionOptions *)options {
    // iOS may drop a hidden scene and connect another one later: the window
    // goes there, with the program that runs in it.
    static UIWindow *only;
    if (!only) {
        UIViewController *controller = [UIViewController new];
        controller.view = [Screen new];
        controller.view.backgroundColor = UIColor.blackColor;
        only = [[UIWindow alloc] initWithWindowScene:(UIWindowScene *)scene];
        only.rootViewController = controller;
    }
    only.windowScene = (UIWindowScene *)scene;
    self.window = only;
    [only makeKeyAndVisible];
    static BOOL again;
    if (!again && getenv("MICRO_TRY") && !strcmp(getenv("MICRO_TRY"), "again")) {
        again = YES;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
            fprintf(stderr, "trial: no scene\n");
            self.window.windowScene = nil;
            self.window = nil;
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
                fprintf(stderr, "trial: another scene\n");
                [[SceneDelegate new] scene:scene willConnectToSession:session options:options];
            });
        });
    }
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
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil, NSStringFromClass(App.class));
    }
}
