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
    if (started || size.width == 0) return;
    started = YES;
    self.multipleTouchEnabled = YES;
    NSString *path = [NSBundle.mainBundle pathForResource:@"program" ofType:@"agcb"];
    NSData *program = [NSData dataWithContentsOfFile:path];
    if (!program) {
        fprintf(stderr, "ios: the app has no program.agcb\n");
        return;
    }
    CGFloat density = UIScreen.mainScreen.scale;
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

@interface App : UIResponder <UIApplicationDelegate>
@property(nonatomic, strong) UIWindow *window;
@end

@implementation App

- (BOOL)application:(UIApplication *)application didFinishLaunchingWithOptions:(NSDictionary *)options {
    self.window = [[UIWindow alloc] initWithFrame:UIScreen.mainScreen.bounds];
    UIViewController *controller = [UIViewController new];
    controller.view = [Screen new];
    controller.view.backgroundColor = UIColor.blackColor;
    self.window.rootViewController = controller;
    [self.window makeKeyAndVisible];
    return YES;
}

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
