// Trial: a screen for the VM. PROGRAM in the environment names the program.
#import <QuartzCore/CAMetalLayer.h>
#import <UIKit/UIKit.h>

void micro_start(const uint8_t *program, size_t length, void *layer, float width, float height, float density);
void micro_tick(void);
void micro_touch(int kind, int id, float x, float y);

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
    CGFloat density = UIScreen.mainScreen.scale;
    CAMetalLayer *layer = (CAMetalLayer *)self.layer;
    layer.contentsScale = density;
    layer.drawableSize = CGSizeMake(size.width * density, size.height * density);
    NSString *name = NSProcessInfo.processInfo.environment[@"PROGRAM"] ?: @"shapes";
    NSData *program = [NSData dataWithContentsOfFile:[NSBundle.mainBundle pathForResource:name ofType:@"agcb"]];
    printf("ios: %s, %zu bytes, %g by %g at %g\n", name.UTF8String, (size_t)program.length, size.width, size.height, density);
    fflush(stdout);
    micro_start(program.bytes, program.length, (__bridge void *)layer, size.width, size.height, density);
    CADisplayLink *link = [CADisplayLink displayLinkWithTarget:self selector:@selector(tick)];
    if (NSProcessInfo.processInfo.environment[@"TOUCH"]) {
        // No tool of the simulator touches the screen, so this is only the way from here to the program.
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 6 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
            micro_touch(0, 1, 300, 600);
            micro_touch(1, 1, 300, 760);
            micro_touch(2, 1, 300, 760);
        });
    }
    [link addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
}

- (void)tick {
    micro_tick();
}

- (void)send:(NSSet<UITouch *> *)touches kind:(int)kind {
    for (UITouch *touch in touches) {
        CGPoint at = [touch locationInView:self];
        micro_touch(kind, (int)(touch.hash & 0xFFFF), at.x, at.y);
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
    [self send:touches kind:2];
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
    // What shows when nothing is drawn.
    controller.view.backgroundColor = UIColor.magentaColor;
    self.window.rootViewController = controller;
    [self.window makeKeyAndVisible];
    return YES;
}
@end

int main(int argc, char **argv) {
#if TARGET_OS_SIMULATOR
    // The Metal of the simulator dies when MoltenVK writes a texture in one.
    setenv("MVK_CONFIG_USE_METAL_ARGUMENT_BUFFERS", "0", 1);
#endif
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil, NSStringFromClass(App.class));
    }
}
