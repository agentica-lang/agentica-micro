// Turns the app in the simulator, whose tools cannot: the check loads this into
// the app, which is as it ships. `notifyutil -p org.agentica.micro.side` lays it
// on its side, and `org.agentica.micro.upright` puts it back.
#import <UIKit/UIKit.h>
#import <notify.h>

static void turn_on(const char *name, UIInterfaceOrientationMask sides) {
    int token;
    notify_register_dispatch(name, &token, dispatch_get_main_queue(), ^(int told) {
        id wish = [[UIWindowSceneGeometryPreferencesIOS alloc] initWithInterfaceOrientations:sides];
        for (UIWindowScene *scene in UIApplication.sharedApplication.connectedScenes) {
            [scene requestGeometryUpdateWithPreferences:wish errorHandler:^(NSError *error) {
                fprintf(stderr, "turn: %s\n", error.localizedDescription.UTF8String);
            }];
        }
    });
}

__attribute__((constructor)) static void start(void) {
    turn_on("org.agentica.micro.side", UIInterfaceOrientationMaskLandscapeRight);
    turn_on("org.agentica.micro.upright", UIInterfaceOrientationMaskPortrait);
}
